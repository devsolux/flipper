//! Relay lifecycle shared by the headless server and the desktop tray: settings, start, graceful
//! stop and restart. Restart re-reads settings and validates them before the running server is
//! touched, so a bad edit never takes a working relay down.
use crate::{AppState, Config, REQUEST_TIMEOUT, router};
use anyhow::{Context, Result, bail, ensure};
use flipper_mcp::security::validate_token;
use std::{
    collections::HashMap,
    io::Read,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};

const CLIENT_TOKEN: &str = "FLIPPER_MCP_CLIENT_TOKEN";
const DEVICE_TOKEN: &str = "FLIPPER_MCP_DEVICE_TOKEN";
const DEVICE_ID: &str = "FLIPPER_MCP_DEVICE_ID";
const BIND: &str = "FLIPPER_MCP_BIND";
const ALLOW_NETWORK_BIND: &str = "FLIPPER_MCP_ALLOW_NETWORK_BIND";
const KEYS: [&str; 5] = [
    CLIENT_TOKEN,
    DEVICE_TOKEN,
    DEVICE_ID,
    BIND,
    ALLOW_NETWORK_BIND,
];
const DEFAULT_DEVICE_ID: &str = "flipper-mcp";
const DEFAULT_BIND: &str = "127.0.0.1:9090";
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
            values
                .remove(key)
                .with_context(|| format!("Required setting {key} is missing"))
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
        ensure!(
            unusable.is_empty(),
            "{} must be 64 hexadecimal characters",
            unusable.join(" and ")
        );
        config.validate()?;
        let bind: SocketAddr = values
            .get(BIND)
            .map_or(DEFAULT_BIND, String::as_str)
            .parse()
            .with_context(|| format!("{BIND} is not a valid socket address"))?;
        ensure!(
            bind.ip().is_loopback()
                || values.get(ALLOW_NETWORK_BIND).map(String::as_str) == Some("true"),
            "Non-loopback binding requires explicit {ALLOW_NETWORK_BIND}=true and an isolated TLS reverse proxy"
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
    let shown = path.display();
    let file =
        std::fs::File::open(path).with_context(|| format!("Cannot open settings file {shown}"))?;
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_file(),
        "Settings file {shown} is not a regular file"
    );
    ensure!(
        metadata.len() <= MAX_SETTINGS_FILE_BYTES,
        "Settings file {shown} is larger than {MAX_SETTINGS_FILE_BYTES} bytes"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            metadata.permissions().mode() & 0o077 == 0,
            "Settings must be readable only by their owner (chmod 600): {shown}"
        );
    }
    let mut text = String::new();
    file.take(MAX_SETTINGS_FILE_BYTES)
        .read_to_string(&mut text)
        .with_context(|| format!("Settings file {shown} is not UTF-8 text"))?;
    parse_settings(&text)
}

fn parse_settings(text: &str) -> Result<HashMap<&'static str, String>> {
    let mut values = HashMap::new();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            bail!("Settings line {number} is not KEY=VALUE");
        };
        let Some(&key) = KEYS.iter().find(|&&known| known == key) else {
            bail!("Settings line {number} has an unknown key");
        };
        ensure!(
            values.insert(key, value.to_owned()).is_none(),
            "Settings line {number} repeats {key}"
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
        .with_context(|| format!("Cannot listen on {bind}"))?;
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
