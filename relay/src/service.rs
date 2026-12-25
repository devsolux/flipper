//! Relay lifecycle shared by the headless server and the desktop tray: settings, start, graceful
//! stop and restart. Restart re-reads settings and validates them before the running server is
//! touched, so a bad edit never takes a working relay down.
use crate::{
    AppState, Config, REQUEST_TIMEOUT,
    i18n::{Language, Message},
    router,
};
use anyhow::{Context, Result, bail, ensure};
use flipper_mcp::security::validate_token;
use std::{
    collections::HashMap,
    fs::{File, Metadata, OpenOptions},
    io::{Read, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};
use uuid::Uuid;

const CLIENT_TOKEN: &str = "FLIPPER_MCP_CLIENT_TOKEN";
const DEVICE_TOKEN: &str = "FLIPPER_MCP_DEVICE_TOKEN";
const DEVICE_ID: &str = "FLIPPER_MCP_DEVICE_ID";
const BIND: &str = "FLIPPER_MCP_BIND";
const ALLOW_NETWORK_BIND: &str = "FLIPPER_MCP_ALLOW_NETWORK_BIND";
/// The language of the tray menu. The relay accepts it, but does not use it.
const LANGUAGE: &str = "FLIPPER_MCP_LANGUAGE";
const KEYS: [&str; 6] = [
    CLIENT_TOKEN,
    DEVICE_TOKEN,
    DEVICE_ID,
    BIND,
    ALLOW_NETWORK_BIND,
    LANGUAGE,
];
const DEFAULT_DEVICE_ID: &str = "flipper-mcp";
const DEFAULT_BIND: &str = "127.0.0.1:9090";
/// The message `SettingsTooLarge` names this limit.
const MAX_SETTINGS_FILE_BYTES: u64 = 16 * 1024;
/// The admitted request ends by itself within `REQUEST_TIMEOUT`; this is only a backstop.
const DRAIN_TIMEOUT: Duration = REQUEST_TIMEOUT.saturating_add(Duration::from_secs(5));
const SERVER_STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// Where settings come from. A file is re-read on every restart and is then the only source of
/// relay settings: file and process-environment values are never mixed.
#[derive(Clone)]
pub enum Source {
    Environment,
    File(PathBuf),
}

impl Source {
    /// The language that was chosen in the menu. `None` means Automatic, also when the setting is
    /// missing, unknown or unreadable.
    pub fn language(&self) -> Option<Language> {
        match self {
            Self::Environment => Language::from_id(&std::env::var(LANGUAGE).ok()?),
            Self::File(path) => {
                let text = read_text(open_settings(path).ok()?.0, path).ok()?;
                Language::from_id(text.lines().find_map(language_of_line)?)
            }
        }
    }

    /// Keeps the choice for the next start. `None` removes it. All other lines stay as they are.
    pub fn save_language(&self, choice: Option<Language>) -> Result<()> {
        let Self::File(path) = self else {
            ensure!(
                self.language() == choice,
                Message::NoSettingsFile {
                    option: "--env-file".into()
                }
            );
            return Ok(());
        };
        let text = read_text(open_settings(path)?.0, path)?;
        let changed = with_language(&text, choice);
        if changed == text {
            return Ok(());
        }
        let file = path.display().to_string();
        ensure!(
            changed.len() as u64 <= MAX_SETTINGS_FILE_BYTES,
            Message::SettingsTooLarge { file }
        );
        replace_file(path, &changed).context(Message::SettingsNotWritten { file })
    }
}

fn language_of_line(line: &str) -> Option<&str> {
    line.strip_prefix(LANGUAGE)?.strip_prefix('=')
}

fn with_language(text: &str, choice: Option<Language>) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut setting = choice.map(|language| format!("{LANGUAGE}={}{newline}", language.id()));
    let mut changed = String::new();
    for line in text.split_inclusive('\n') {
        match language_of_line(line) {
            None => changed.push_str(line),
            // The first one is replaced; the relay would refuse a second one.
            Some(_) => changed.push_str(&setting.take().unwrap_or_default()),
        }
    }
    if let Some(setting) = setting {
        if !changed.is_empty() && !changed.ends_with('\n') {
            changed.push_str(newline);
        }
        changed.push_str(&setting);
    }
    changed
}

/// Replaces the file in one step, so that an interruption never leaves half of the tokens behind. A
/// link to the file and its permissions stay, and a write-protected file is not changed.
fn replace_file(path: &Path, text: &str) -> std::io::Result<()> {
    let path = path.canonicalize()?;
    let permissions = std::fs::metadata(&path)?.permissions();
    if permissions.readonly() {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    let mut name = path.clone().into_os_string();
    name.push(format!(".{}.tmp", Uuid::new_v4()));
    let new = PathBuf::from(name);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let replaced = options.open(&new).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.set_permissions(permissions)?;
        file.sync_all()?;
        std::fs::rename(&new, &path)
    });
    if replaced.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    replaced
}

/// Validated settings. Deliberately not `Debug`: it holds both tokens.
pub struct Settings {
    config: Config,
    bind: SocketAddr,
}

impl Settings {
    pub fn load(source: &Source) -> Result<Self> {
        let values = match source {
            Source::Environment => KEYS
                .iter()
                .filter_map(|&key| std::env::var(key).ok().map(|value| (key, value)))
                .collect(),
            Source::File(path) => read_settings_file(path)?,
        };
        Self::from_values(values)
    }

    fn from_values(mut values: HashMap<&'static str, String>) -> Result<Self> {
        let mut required = |key: &str| {
            values.remove(key).with_context(|| Message::SettingMissing {
                setting: key.into(),
            })
        };
        let config = Config {
            client_token: required(CLIENT_TOKEN)?,
            device_token: required(DEVICE_TOKEN)?,
            device_id: values
                .remove(DEVICE_ID)
                .unwrap_or_else(|| DEFAULT_DEVICE_ID.into()),
        };
        let unusable: Vec<_> = [
            (DEVICE_TOKEN, &config.device_token),
            (CLIENT_TOKEN, &config.client_token),
        ]
        .into_iter()
        .filter(|(_, token)| validate_token(token).is_err())
        .map(|(key, _)| key)
        .collect();
        match unusable[..] {
            [] => {}
            [setting] => bail!(Message::TokenInvalid {
                setting: setting.into()
            }),
            [first, second, ..] => bail!(Message::TokensInvalid {
                first: first.into(),
                second: second.into()
            }),
        }
        config.validate()?;
        let bind: SocketAddr = values
            .get(BIND)
            .map_or(DEFAULT_BIND, String::as_str)
            .parse()
            .with_context(|| Message::AddressInvalid {
                setting: BIND.into(),
            })?;
        ensure!(
            bind.ip().is_loopback()
                || values.get(ALLOW_NETWORK_BIND).map(String::as_str) == Some("true"),
            Message::NetworkAddress {
                setting: format!("{ALLOW_NETWORK_BIND}=true")
            }
        );
        Ok(Self { config, bind })
    }

    pub fn bind(&self) -> SocketAddr {
        self.bind
    }
}

/// Reads a `KEY=VALUE` file in the format of `config/relay.env.example`. Values are literal (no
/// quoting or expansion). Errors name keys and line numbers, never values.
fn read_settings_file(path: &Path) -> Result<HashMap<&'static str, String>> {
    let (file, metadata) = open_settings(path)?;
    #[cfg(not(unix))]
    let _ = metadata;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            metadata.permissions().mode() & 0o077 == 0,
            Message::SettingsNotPrivate {
                file: path.display().to_string()
            }
        );
    }
    parse_settings(&read_text(file, path)?)
}

fn open_settings(path: &Path) -> Result<(File, Metadata)> {
    let shown = || path.display().to_string();
    let file = File::open(path).with_context(|| Message::SettingsNotOpened { file: shown() })?;
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_file(),
        Message::SettingsNotAFile { file: shown() }
    );
    ensure!(
        metadata.len() <= MAX_SETTINGS_FILE_BYTES,
        Message::SettingsTooLarge { file: shown() }
    );
    Ok((file, metadata))
}

fn read_text(file: File, path: &Path) -> Result<String> {
    let mut text = String::new();
    file.take(MAX_SETTINGS_FILE_BYTES)
        .read_to_string(&mut text)
        .with_context(|| Message::SettingsNotText {
            file: path.display().to_string(),
        })?;
    Ok(text)
}

fn parse_settings(text: &str) -> Result<HashMap<&'static str, String>> {
    let mut values = HashMap::new();
    for (index, line) in text.lines().enumerate() {
        let number = (index + 1).to_string();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            bail!(Message::LineInvalid { line: number });
        };
        let Some(&key) = KEYS.iter().find(|&&known| known == key) else {
            bail!(Message::LineUnknown { line: number });
        };
        ensure!(
            values.insert(key, value.to_owned()).is_none(),
            Message::LineRepeated {
                line: number,
                setting: key.into()
            }
        );
    }
    Ok(values)
}

/// A listening relay. Dropping it without [`Running::stop`] leaves the server task running.
pub struct Running {
    state: Arc<AppState>,
    bind: SocketAddr,
    shutdown: oneshot::Sender<()>,
    task: JoinHandle<std::io::Result<()>>,
}

pub async fn start(settings: Settings) -> Result<Running> {
    let Settings { config, bind } = settings;
    let state = AppState::new(config)?;
    let listener = TcpListener::bind(bind)
        .await
        .with_context(|| Message::ListenFailed {
            address: bind.to_string(),
        })?;
    let bind = listener.local_addr()?;
    let (shutdown, stopped) = oneshot::channel();
    let server = axum::serve(listener, router(state.clone())).with_graceful_shutdown(async {
        let _ = stopped.await;
    });
    let task = tokio::spawn(async move { server.await });
    Ok(Running {
        state,
        bind,
        shutdown,
        task,
    })
}

impl Running {
    pub fn bind(&self) -> SocketAddr {
        self.bind
    }

    /// Graceful stop. New requests and device sessions are refused and the listener closes. The
    /// request already admitted runs to completion (its own timeout bounds it), and only then is
    /// the device tunnel closed. Nothing is cancelled early or retried.
    pub async fn stop(self) {
        let Self {
            state,
            shutdown,
            mut task,
            ..
        } = self;
        state.close();
        let _ = shutdown.send(());
        let drain = async {
            while !state.is_idle() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        if tokio::time::timeout(DRAIN_TIMEOUT, drain).await.is_err() {
            tracing::warn!("A request was still pending at stop; its outcome is unknown");
        }
        state.disconnect_device();
        match tokio::time::timeout(SERVER_STOP_TIMEOUT, &mut task).await {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(error))) => tracing::warn!(%error, "Relay server ended with an error"),
            Ok(Err(error)) => tracing::warn!(%error, "Relay server task failed"),
            Err(_) => {
                task.abort();
                tracing::warn!("Relay connections did not close in time and were aborted");
            }
        }
    }
}

/// Owns at most one running relay and restarts it from its settings source.
pub struct Supervisor {
    source: Source,
    running: Option<Running>,
}

impl Supervisor {
    pub fn new(source: Source) -> Self {
        Self {
            source,
            running: None,
        }
    }

    /// The address of the running relay, if one is running.
    pub fn bind(&self) -> Option<SocketAddr> {
        self.running.as_ref().map(Running::bind)
    }

    /// Start, or restart with freshly loaded settings. Invalid settings leave a running relay
    /// untouched. If the new relay cannot listen after the old one stopped, none is running.
    pub async fn restart(&mut self) -> Result<SocketAddr> {
        let settings = Settings::load(&self.source)?;
        if let Some(running) = self.running.take() {
            running.stop().await;
        }
        let running = start(settings).await?;
        let bind = running.bind();
        self.running = Some(running);
        Ok(bind)
    }

    pub async fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            running.stop().await;
        }
    }
}

/// What an operating-system signal asks the relay to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// SIGINT (Ctrl-C) or SIGTERM.
    Stop,
    /// SIGHUP: reload settings and restart.
    Restart,
}

/// Process signals as relay commands.
pub struct Signals {
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
    #[cfg(unix)]
    hangup: tokio::signal::unix::Signal,
}

impl Signals {
    #[cfg(unix)]
    pub fn new() -> Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
            hangup: signal(SignalKind::hangup())?,
        })
    }

    #[cfg(not(unix))]
    pub fn new() -> Result<Self> {
        Ok(Self {})
    }

    #[cfg(unix)]
    pub async fn next(&mut self) -> Signal {
        tokio::select! {
            _ = self.interrupt.recv() => Signal::Stop,
            _ = self.terminate.recv() => Signal::Stop,
            _ = self.hangup.recv() => Signal::Restart,
        }
    }

    #[cfg(not(unix))]
    pub async fn next(&mut self) -> Signal {
        let _ = tokio::signal::ctrl_c().await;
        Signal::Stop
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const DEVICE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn values(bind: &str) -> HashMap<&'static str, String> {
        HashMap::from([
            (CLIENT_TOKEN, CLIENT.to_owned()),
            (DEVICE_TOKEN, DEVICE.to_owned()),
            (BIND, bind.to_owned()),
        ])
    }

    fn settings_file(name: &str, text: &str, mode: u32) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "flipper-mcp-relay-{}-{name}.env",
            std::process::id()
        ));
        std::fs::write(&path, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        #[cfg(not(unix))]
        let _ = mode;
        path
    }

    #[test]
    fn settings_default_to_loopback_and_reject_network_binds() {
        let settings = Settings::from_values(values(DEFAULT_BIND)).unwrap();
        assert_eq!(settings.bind(), DEFAULT_BIND.parse().unwrap());
        assert!(Settings::from_values(values("0.0.0.0:9090")).is_err());
        let mut allowed = values("0.0.0.0:9090");
        allowed.insert(ALLOW_NETWORK_BIND, "true".into());
        assert!(Settings::from_values(allowed).is_ok());
        let mut missing = values(DEFAULT_BIND);
        missing.remove(CLIENT_TOKEN);
        assert!(Settings::from_values(missing).is_err());
    }

    #[test]
    fn settings_file_is_strict_and_never_echoes_values() {
        let parsed = parse_settings(&format!(
            "# comment\n\n{CLIENT_TOKEN}={CLIENT}\r\n{DEVICE_TOKEN}={DEVICE}\n{DEVICE_ID}=bench-1\n"
        ))
        .unwrap();
        assert_eq!(parsed[DEVICE_ID], "bench-1");
        assert_eq!(
            parsed[CLIENT_TOKEN], CLIENT,
            "CRLF line endings are accepted"
        );
        for (text, expected) in [
            (format!("{CLIENT}\n"), "line 1 is not KEY=VALUE"),
            (format!("UNKNOWN={CLIENT}\n"), "line 1 has an unknown key"),
            (
                format!(" {CLIENT_TOKEN}={CLIENT}\n"),
                "line 1 has an unknown key",
            ),
            (
                format!("{CLIENT_TOKEN}={CLIENT}\n{CLIENT_TOKEN}={DEVICE}\n"),
                "line 2 repeats",
            ),
        ] {
            let error = format!("{:#}", parse_settings(&text).unwrap_err());
            assert!(error.contains(expected), "{error}");
            assert!(
                !error.contains(CLIENT) && !error.contains(DEVICE),
                "{error}"
            );
        }
    }

    #[test]
    fn the_language_is_kept_without_touching_the_other_settings() {
        let others =
            format!("# mine\r\n{CLIENT_TOKEN}={CLIENT}\r\n\r\n{DEVICE_TOKEN}={DEVICE}\r\n");
        let path = settings_file("language", &others, 0o600);
        let source = Source::File(path.clone());
        assert_eq!(source.language(), None);

        source.save_language(Some(Language::Arabic)).unwrap();
        assert_eq!(source.language(), Some(Language::Arabic));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            format!("{others}{LANGUAGE}=ar\r\n")
        );
        assert!(Settings::load(&source).is_ok(), "the relay accepts it");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        source.save_language(None).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), others);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn one_language_line_replaces_all_others() {
        let german = Some(Language::German);
        for (before, choice, after) in [
            ("", german, format!("{LANGUAGE}=de\n")),
            ("A=1", german, format!("A=1\n{LANGUAGE}=de\n")),
            ("A=1", None, "A=1".into()),
            (
                &format!("{LANGUAGE}=xx\nA=1\n{LANGUAGE}=fr"),
                german,
                format!("{LANGUAGE}=de\nA=1\n"),
            ),
            (
                &format!("# {LANGUAGE}=fr\n{LANGUAGE}=fr\nA=1\n"),
                None,
                format!("# {LANGUAGE}=fr\nA=1\n"),
            ),
        ] {
            assert_eq!(with_language(before, choice), after, "{before:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_language_that_cannot_be_saved_is_an_error_and_changes_nothing() {
        use std::os::unix::fs::symlink;
        let secret = format!("{CLIENT_TOKEN}={CLIENT}\n");
        let protected = settings_file("protected", &secret, 0o400);
        let full = settings_file(
            "full",
            &format!("#{}", "x".repeat(MAX_SETTINGS_FILE_BYTES as usize - 1)),
            0o600,
        );
        for path in [&protected, &full, &std::env::temp_dir()] {
            let before = std::fs::read(path).ok();
            let error = Source::File(path.clone())
                .save_language(Some(Language::French))
                .unwrap_err();
            assert!(!format!("{error:#}").contains(CLIENT));
            assert_eq!(std::fs::read(path).ok(), before);
        }
        // A link to the settings stays a link.
        let target = settings_file("target", &secret, 0o600);
        let link = target.with_extension("link");
        symlink(&target, &link).unwrap();
        let source = Source::File(link.clone());
        source.save_language(Some(Language::French)).unwrap();
        assert!(link.is_symlink());
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            format!("{secret}{LANGUAGE}=fr\n")
        );
        for path in [protected, full, link, target] {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn the_message_names_the_size_limit() {
        let file = String::new();
        let text = Message::SettingsTooLarge { file }.to_string();
        assert!(text.contains(&format!("{} KB", MAX_SETTINGS_FILE_BYTES / 1024)));
    }

    #[cfg(unix)]
    #[test]
    fn settings_file_must_be_private() {
        let text = format!("{CLIENT_TOKEN}={CLIENT}\n{DEVICE_TOKEN}={DEVICE}\n");
        let open = settings_file("open", &text, 0o644);
        let error = format!(
            "{:#}",
            Settings::load(&Source::File(open.clone())).err().unwrap()
        );
        assert!(error.contains("chmod 600"), "{error}");
        let private = settings_file("private", &text, 0o600);
        assert!(Settings::load(&Source::File(private.clone())).is_ok());
        for path in [open, private] {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[tokio::test]
    async fn restart_keeps_the_relay_when_new_settings_are_invalid() {
        let path = settings_file(
            "restart",
            &format!("{CLIENT_TOKEN}={CLIENT}\n{DEVICE_TOKEN}={DEVICE}\n{BIND}=127.0.0.1:0\n"),
            0o600,
        );
        let mut supervisor = Supervisor::new(Source::File(path.clone()));
        let first = supervisor.restart().await.unwrap();
        assert!(tokio::net::TcpStream::connect(first).await.is_ok());

        // Same token for client and device is invalid: the running relay must stay up.
        std::fs::write(
            &path,
            format!("{CLIENT_TOKEN}={CLIENT}\n{DEVICE_TOKEN}={CLIENT}\n{BIND}=127.0.0.1:0\n"),
        )
        .unwrap();
        assert!(supervisor.restart().await.is_err());
        assert_eq!(supervisor.bind(), Some(first));

        std::fs::write(
            &path,
            format!("{CLIENT_TOKEN}={CLIENT}\n{DEVICE_TOKEN}={DEVICE}\n{BIND}=127.0.0.1:0\n"),
        )
        .unwrap();
        let second = supervisor.restart().await.unwrap();
        assert_eq!(supervisor.bind(), Some(second));
        assert!(tokio::net::TcpStream::connect(second).await.is_ok());

        supervisor.stop().await;
        assert_eq!(supervisor.bind(), None);
        assert!(tokio::net::TcpStream::connect(second).await.is_err());
        std::fs::remove_file(path).unwrap();
    }
}
