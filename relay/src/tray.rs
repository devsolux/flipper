//! Desktop tray: a status line, the language, Restart and Quit. The tray owns the main thread (macOS
//! requires it); the relay runs on a Tokio runtime and reports its state back through the event loop.
//!
//! Restart re-reads settings and keeps the running relay when they are invalid. Restart and Quit
//! both stop gracefully: new work is refused, the admitted request finishes, then the tunnel
//! closes. Nothing is cancelled early or retried. A quit request from macOS (logout, another
//! program) stops the relay the same way.
//!
//! Every text is made from the current state and language, so a new language applies at once. The
//! menu follows Apple's Human Interface Guidelines: the state first, then what people use often, Quit
//! last, and only the state has an icon. Only the Mac has an About window, because the Linux tray
//! comes without a toolkit for windows.
use crate::desktop;
use anyhow::{Context, Error, Result, ensure};
#[cfg(target_os = "macos")]
use flipper_mcp_relay::about::{About, bundled_notes};
use flipper_mcp_relay::{
    APP_ID, APP_NAME,
    i18n::{Language, Message, explain, isolate, resolve, shorten},
    service::{Signal, Signals, Source, Supervisor},
};
use std::{net::SocketAddr, sync::Arc};
use tokio::{runtime::Runtime, sync::mpsc, task::JoinHandle};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{
        CheckMenuItem, IconMenuItem, Menu, MenuEvent, MenuItem, NativeIcon, PredefinedMenuItem,
        Submenu,
        accelerator::{Accelerator, CMD_OR_CTRL, Code},
    },
};
use winit::{
    application::ApplicationHandler,
    event::{StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    window::WindowId,
};

/// One shape without colors, which macOS adapts to the menu bar: 18 points at two pixels per point.
#[cfg(target_os = "macos")]
const ICON_PNG: &[u8] = include_bytes!("../../assets/menu-bar.png");
#[cfg(not(target_os = "macos"))]
const ICON_PNG: &[u8] = include_bytes!("../../assets/flipper.png");
const OPEN_SETTINGS: &str = "open-settings";
const RESTART: &str = "restart";
const ABOUT: &str = "about";
const QUIT: &str = "quit";
/// Followed by a language ID, or by nothing for Automatic.
const LANGUAGE: &str = "language-";
const MAX_ERROR_CHARS: usize = 160;

/// Opens the settings for editing. Only the Mac app has a fixed settings file and thus this item.
pub type OpenSettings = Box<dyn Fn()>;

enum Command {
    Restart,
    Quit,
}

enum Status {
    Starting,
    Running(SocketAddr),
    Restarting,
    /// New settings were rejected; the relay keeps running on its previous settings.
    RestartRefused {
        bind: SocketAddr,
        error: Error,
    },
    Failed(Error),
    Stopping,
    Stopped,
}

enum UserEvent {
    Menu(MenuEvent),
    Status(Status),
    /// The preferred languages of the system may be different now.
    CheckLanguage,
}

pub fn run(source: Source, open_settings: Option<OpenSettings>) -> Result<()> {
    #[cfg_attr(not(target_os = "macos"), expect(unused_mut))]
    let mut builder = EventLoop::<UserEvent>::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        // A menu-bar app: no Dock icon and no application menu.
        builder
            .with_activation_policy(ActivationPolicy::Accessory)
            .with_default_menu(false);
    }
    let event_loop = builder
        .build()
        .context("No desktop session for the tray; run without --tray for a headless relay")?;
    let proxy = event_loop.create_proxy();
    let menu_proxy = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let _ = menu_proxy.send_event(UserEvent::Menu(event));
    })));

    let language_proxy = proxy.clone();
    desktop::watch_languages(move || {
        let _ = language_proxy.send_event(UserEvent::CheckLanguage);
    });

    let runtime = Runtime::new().context("Cannot start the async runtime")?;
    let (commands, receiver) = mpsc::channel(4);
    let relay = runtime.spawn(supervise(source.clone(), receiver, proxy));
    let language = LanguageSetting::load(source, &desktop::preferred_languages());
    let mut app = TrayApp {
        runtime,
        relay: Some(relay),
        commands: Some(commands),
        open_settings,
        status: Status::Starting,
        language,
        ui: None,
        #[cfg(target_os = "macos")]
        about: None,
        failure: None,
    };
    let looped = event_loop.run_app(&mut app);
    MenuEvent::set_event_handler(None);
    app.stop_relay();
    looped.context("The tray event loop failed")?;
    app.failure.map_or(Ok(()), Err)
}

async fn supervise(
    source: Source,
    mut commands: mpsc::Receiver<Command>,
    proxy: EventLoopProxy<UserEvent>,
) {
    let report = |status| {
        let _ = proxy.send_event(UserEvent::Status(status));
    };
    let mut signals = Signals::new()
        .inspect_err(|error| tracing::warn!("Signals are not handled: {error:#}"))
        .ok();
    let mut supervisor = Supervisor::new(source);
    report(Status::Starting);
    let result = supervisor.restart().await;
    report(after_restart(result, &supervisor));
    loop {
        let signal = async {
            match signals.as_mut() {
                Some(signals) => signals.next().await,
                None => std::future::pending::<Signal>().await,
            }
        };
        let command = tokio::select! {
            command = commands.recv() => command.unwrap_or(Command::Quit),
            signal = signal => match signal {
                Signal::Stop => Command::Quit,
                Signal::Restart => Command::Restart,
            },
        };
        match command {
            Command::Restart => {
                report(match supervisor.bind() {
                    Some(_) => Status::Restarting,
                    None => Status::Starting,
                });
                let result = supervisor.restart().await;
                report(after_restart(result, &supervisor));
            }
            Command::Quit => break,
        }
    }
    report(Status::Stopping);
    supervisor.stop().await;
    report(Status::Stopped);
}

fn after_restart(result: Result<SocketAddr>, supervisor: &Supervisor) -> Status {
    match (result, supervisor.bind()) {
        (Ok(bind), _) => {
            tracing::info!(%bind, "{APP_NAME} relay listening; single-device mode");
            Status::Running(bind)
        }
        (Err(error), Some(bind)) => {
            tracing::error!("Restart refused; the relay keeps its previous settings: {error:#}");
            Status::RestartRefused { bind, error }
        }
        (Err(error), None) => {
            tracing::error!("The relay is not running: {error:#}");
            Status::Failed(error)
        }
    }
}

/// One menu line. Errors name settings and addresses, never token values.
fn brief(error: &Error, language: Language) -> String {
    shorten(explain(error, language), MAX_ERROR_CHARS)
}

/// The language of the menu and where the choice is kept. `system` is always the current list of the
/// user's preferred languages.
struct LanguageSetting {
    source: Source,
    /// `None` is Automatic: the system decides, and the result is never saved as a choice.
    choice: Option<Language>,
    active: Language,
    /// The choice applies until the program ends, because saving it failed.
    not_saved: Option<Error>,
}

impl LanguageSetting {
    fn load(source: Source, system: &[String]) -> Self {
        let choice = source.language();
        Self {
            source,
            choice,
            active: resolve(choice, system),
            not_saved: None,
        }
    }

    fn choose(&mut self, choice: Option<Language>, system: &[String]) {
        self.choice = choice;
        self.not_saved = self
            .source
            .save_language(choice)
            .inspect_err(|error| tracing::error!("The language was not saved: {error:#}"))
            .err();
        self.active = resolve(choice, system);
    }

    /// Follows the system in Automatic. Tells whether the language is a different one now.
    fn follow(&mut self, system: &[String]) -> bool {
        let before = self.active;
        self.active = resolve(self.choice, system);
        self.active != before
    }

    /// A restart reads the settings again, and tries once more to save a choice.
    fn reload(&mut self, system: &[String]) {
        if self.not_saved.is_some() {
            self.choose(self.choice, system);
        } else {
            *self = Self::load(self.source.clone(), system);
        }
    }
}

struct TrayApp {
    runtime: Runtime,
    relay: Option<JoinHandle<()>>,
    commands: Option<mpsc::Sender<Command>>,
    open_settings: Option<OpenSettings>,
    status: Status,
    language: LanguageSetting,
    ui: Option<Ui>,
    /// The window that was opened last. It may be closed by now.
    #[cfg(target_os = "macos")]
    about: Option<About>,
    failure: Option<Error>,
}

impl TrayApp {
    fn send(&self, event_loop: &ActiveEventLoop, command: Command) {
        // A full queue already holds a pending Restart or Quit, so the click adds nothing. A
        // closed one means the relay task is gone and there is nothing left to stop.
        if let Some(commands) = &self.commands
            && let Err(mpsc::error::TrySendError::Closed(_)) = commands.try_send(command)
        {
            event_loop.exit();
        }
    }

    fn refresh(&mut self) {
        if let Some(ui) = &mut self.ui {
            ui.show(&View::new(&self.status, &self.language));
        }
        #[cfg(target_os = "macos")]
        if let Some(about) = &self.about {
            about.translate(self.language.active);
        }
    }

    /// Opens the window, or brings the open one to the front.
    #[cfg(target_os = "macos")]
    fn show_about(&mut self) {
        let open = self.about.take().filter(About::is_open);
        let about = open.unwrap_or_else(|| {
            let notes = bundled_notes();
            About::new(notes.as_ref(), self.language.active)
        });
        about.show();
        self.about = Some(about);
    }

    /// Waits until the relay has stopped. After the first call there is nothing left to do.
    fn stop_relay(&mut self) {
        // A closed command channel makes the relay stop, whatever ended the loop.
        self.commands = None;
        if let Some(relay) = self.relay.take()
            && let Err(error) = self.runtime.block_on(relay)
        {
            let error = Error::new(error).context("The relay task failed while stopping");
            self.failure.get_or_insert(error);
        }
    }
}

impl ApplicationHandler<UserEvent> for TrayApp {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        // macOS: the tray must be created once the loop runs, not before.
        if cause == StartCause::Init {
            match Ui::new(self.open_settings.is_some()) {
                Ok(ui) => {
                    self.ui = Some(ui);
                    self.refresh();
                }
                Err(error) => {
                    self.failure = Some(error.context("Cannot create the tray"));
                    self.send(event_loop, Command::Quit);
                }
            }
        }
    }

    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Menu(event) if event.id == OPEN_SETTINGS => {
                if let Some(open) = &self.open_settings {
                    open();
                }
            }
            UserEvent::Menu(event) if event.id == RESTART => {
                self.send(event_loop, Command::Restart);
            }
            #[cfg(target_os = "macos")]
            UserEvent::Menu(event) if event.id == ABOUT => self.show_about(),
            UserEvent::Menu(event) if event.id == QUIT => self.send(event_loop, Command::Quit),
            UserEvent::Menu(event) => {
                if let Some(id) = event.id.as_ref().strip_prefix(LANGUAGE) {
                    let choice = Language::from_id(id);
                    self.language
                        .choose(choice, &desktop::preferred_languages());
                    self.refresh();
                }
            }
            UserEvent::CheckLanguage => {
                if self.language.follow(&desktop::preferred_languages()) {
                    self.refresh();
                }
            }
            UserEvent::Status(Status::Stopped) => event_loop.exit(),
            UserEvent::Status(status) => {
                if matches!(status, Status::Starting | Status::Restarting) {
                    self.language.reload(&desktop::preferred_languages());
                }
                self.status = status;
                self.refresh();
            }
        }
    }

    /// When macOS ends the app, the process is gone right after this call and `run` never returns.
    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.stop_relay();
    }
}

/// The dot next to the state. The text always says the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Light {
    Green,
    Yellow,
    Red,
}

impl Light {
    fn icon(self) -> NativeIcon {
        match self {
            Self::Green => NativeIcon::StatusAvailable,
            Self::Yellow => NativeIcon::StatusPartiallyAvailable,
            Self::Red => NativeIcon::StatusUnavailable,
        }
    }
}

/// Everything the menu shows, in one language.
#[derive(Debug, PartialEq, Eq)]
struct View {
    rtl: bool,
    light: Light,
    running: bool,
    /// The state in one sentence, and the same as a title with details.
    status: String,
    title: String,
    details: Vec<String>,
    not_saved: Option<String>,
    open_settings: String,
    language_menu: String,
    automatic: String,
    /// In the order of `Language::ALL`.
    languages: [String; 6],
    choice: Option<Language>,
    restart: String,
    can_restart: bool,
    about: String,
    quit: String,
    can_quit: bool,
    tooltip: String,
}

impl View {
    fn new(status: &Status, setting: &LanguageSetting) -> Self {
        let language = setting.active;
        let text = |message: Message| message.text(language);
        let (light, title, details, sentence) = match status {
            Status::Starting => (Light::Yellow, Message::Starting, vec![], Message::Starting),
            Status::Running(bind) => {
                let address = bind.to_string();
                let details = vec![address.clone()];
                (
                    Light::Green,
                    Message::On,
                    details,
                    Message::Running { address },
                )
            }
            Status::Restarting => (
                Light::Yellow,
                Message::Restarting,
                vec![],
                Message::Restarting,
            ),
            Status::RestartRefused { bind, error } => {
                let address = bind.to_string();
                let error = brief(error, language);
                let refused = text(Message::NotRestarted {
                    error: error.clone(),
                });
                let details = vec![address.clone(), refused];
                (
                    Light::Yellow,
                    Message::On,
                    details,
                    Message::RestartRefused { address, error },
                )
            }
            Status::Failed(error) => {
                let error = brief(error, language);
                let details = vec![error.clone()];
                (
                    Light::Red,
                    Message::Stopped,
                    details,
                    Message::Failed { error },
                )
            }
            Status::Stopping => (Light::Yellow, Message::Stopping, vec![], Message::Stopping),
            Status::Stopped => (Light::Red, Message::Stopped, vec![], Message::Stopped),
        };
        let has_relay = !matches!(status, Status::Starting | Status::Failed(_));
        let status_text = text(sentence);
        Self {
            rtl: language.is_rtl(),
            light,
            running: matches!(status, Status::Running(_) | Status::RestartRefused { .. }),
            title: text(title),
            details,
            not_saved: setting.not_saved.as_ref().map(|error| {
                let error = brief(error, language);
                text(Message::LanguageNotSaved { error })
            }),
            open_settings: text(Message::OpenSettings),
            language_menu: text(Message::LanguageMenu),
            automatic: text(match setting.choice {
                None => Message::AutomaticNow {
                    language: language.name().into(),
                },
                Some(_) => Message::Automatic,
            }),
            languages: Language::ALL.map(|each| {
                if each.is_rtl() == language.is_rtl() {
                    each.name().into()
                } else {
                    isolate(each.name())
                }
            }),
            choice: setting.choice,
            restart: text(if has_relay {
                Message::Restart
            } else {
                Message::Start
            }),
            can_restart: matches!(
                status,
                Status::Running(_) | Status::RestartRefused { .. } | Status::Failed(_)
            ),
            about: text(Message::About {
                app: APP_NAME.into(),
            }),
            quit: text(Message::Quit {
                app: APP_NAME.into(),
            }),
            can_quit: !matches!(status, Status::Stopping | Status::Stopped),
            tooltip: text(Message::Tooltip {
                app: APP_NAME.into(),
                status: status_text.clone(),
            }),
            status: status_text,
        }
    }
}

struct Ui {
    tray: TrayIcon,
    menu: Menu,
    status: IconMenuItem,
    not_saved: MenuItem,
    shows_not_saved: bool,
    open_settings: MenuItem,
    language_menu: Submenu,
    automatic: CheckMenuItem,
    languages: [CheckMenuItem; 6],
    restart: MenuItem,
    about: MenuItem,
    quit: MenuItem,
}

impl Ui {
    /// The texts follow with the first call of `show`.
    fn new(settings_item: bool) -> Result<Self> {
        // The usual shortcuts of a Mac app. They work while the menu is open.
        let shortcut = |key| Some(Accelerator::new(CMD_OR_CTRL, key));
        let status = IconMenuItem::with_id("status", "", false, None, None);
        let not_saved = MenuItem::with_id("not-saved", "", false, None);
        let open_settings = MenuItem::with_id(OPEN_SETTINGS, "", true, shortcut(Code::Comma));
        let restart = MenuItem::with_id(RESTART, "", false, shortcut(Code::KeyR));
        let about = MenuItem::with_id(ABOUT, "", true, None);
        let quit = MenuItem::with_id(QUIT, "", true, shortcut(Code::KeyQ));
        let automatic = CheckMenuItem::with_id(LANGUAGE, "", true, false, None);
        let languages = Language::ALL.map(|language| {
            CheckMenuItem::with_id(
                format!("{LANGUAGE}{}", language.id()),
                "",
                true,
                false,
                None,
            )
        });
        let language_menu = Submenu::new("", true);
        language_menu.append_items(&[&automatic, &PredefinedMenuItem::separator()])?;
        for language in &languages {
            language_menu.append(language)?;
        }
        let separator = PredefinedMenuItem::separator;
        let menu = Menu::with_items(&[&status, &separator(), &restart, &separator()])?;
        if settings_item {
            menu.append(&open_settings)?;
        }
        menu.append_items(&[&language_menu, &separator()])?;
        if cfg!(target_os = "macos") {
            menu.append(&about)?;
        }
        menu.append(&quit)?;
        let (rgba, width, height) = decode_icon()?;
        let icon = Icon::from_rgba_with_scale(rgba, width, height, 2.0)?;
        let tray = TrayIconBuilder::new().with_id(APP_ID);
        #[cfg(target_os = "macos")]
        let tray = tray.with_icon_templated(icon);
        #[cfg(not(target_os = "macos"))]
        let tray = tray.with_icon(icon);
        let tray = tray
            .with_tooltip(APP_NAME)
            .with_menu(Box::new(menu.clone()))
            .build()?;
        Ok(Self {
            tray,
            menu,
            status,
            not_saved,
            shows_not_saved: false,
            open_settings,
            language_menu,
            automatic,
            languages,
            restart,
            about,
            quit,
        })
    }

    fn show(&mut self, view: &View) {
        self.status.set_native_icon(Some(view.light.icon()));
        self.status.set_text(&view.status);
        self.not_saved
            .set_text(view.not_saved.as_deref().unwrap_or_default());
        if view.not_saved.is_some() != self.shows_not_saved {
            let changed = if self.shows_not_saved {
                self.menu.remove(&self.not_saved)
            } else {
                self.menu.insert(&self.not_saved, 1)
            };
            match changed {
                Ok(()) => self.shows_not_saved = !self.shows_not_saved,
                Err(error) => tracing::error!("Cannot change the menu: {error}"),
            }
        }
        desktop::show_state(&self.menu, 0, Some(&view.title), &view.details, view.rtl);
        if self.shows_not_saved {
            let notice = view.not_saved.as_slice();
            desktop::show_state(&self.menu, 1, None, notice, view.rtl);
        }
        self.open_settings.set_text(&view.open_settings);
        self.language_menu.set_text(&view.language_menu);
        // A click has already toggled its item, so every check mark is set again.
        self.automatic.set_text(&view.automatic);
        self.automatic.set_checked(view.choice.is_none());
        for ((item, language), name) in self
            .languages
            .iter()
            .zip(Language::ALL)
            .zip(&view.languages)
        {
            item.set_text(name);
            item.set_checked(view.choice == Some(language));
        }
        self.restart.set_text(&view.restart);
        self.restart.set_enabled(view.can_restart);
        self.about.set_text(&view.about);
        self.quit.set_text(&view.quit);
        self.quit.set_enabled(view.can_quit);
        desktop::set_direction(&self.menu, view.rtl);
        let _ = self.tray.set_tooltip(Some(&view.tooltip));
        desktop::show_activity(&self.tray, view.running, &view.tooltip);
    }
}

/// The icon as 8-bit RGBA.
fn decode_icon() -> Result<(Vec<u8>, u32, u32)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(ICON_PNG));
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info()?;
    let mut rgba = vec![0; reader.output_buffer_size().context("Icon is too large")?];
    let frame = reader.next_frame(&mut rgba)?;
    ensure!(
        frame.color_type == png::ColorType::Rgba && frame.bit_depth == png::BitDepth::Eight,
        "Icon did not decode to 8-bit RGBA"
    );
    rgba.truncate(frame.buffer_size());
    Ok((rgba, frame.width, frame.height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_decodes_to_square_rgba() {
        let (rgba, width, height) = decode_icon().unwrap();
        let side = if cfg!(target_os = "macos") { 36 } else { 256 };
        assert_eq!((width, height), (side, side));
        assert_eq!(rgba.len(), (side * side * 4) as usize);
    }

    /// A settings file of its own for each test, removed at the end.
    struct SettingsFile(std::path::PathBuf);

    impl SettingsFile {
        fn new(name: &str, language: &str) -> Self {
            let name = format!("flipper-mcp-tray-{}-{name}.env", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::write(&path, format!("# mine\n{language}")).unwrap();
            Self(path)
        }

        /// What the menu loads when the program starts.
        fn start(&self, system: &[&str]) -> LanguageSetting {
            LanguageSetting::load(Source::File(self.0.clone()), &tags(system))
        }

        fn text(&self) -> String {
            std::fs::read_to_string(&self.0).unwrap()
        }
    }

    impl Drop for SettingsFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn tags(system: &[&str]) -> Vec<String> {
        system.iter().map(|&tag| tag.to_owned()).collect()
    }

    fn view(setting: &LanguageSetting) -> View {
        View::new(&Status::Running(([127, 0, 0, 1], 9090).into()), setting)
    }

    #[test]
    fn status_lines_are_bounded() {
        let long = anyhow::anyhow!("{}", "x".repeat(500));
        assert_eq!(
            brief(&long, Language::English).chars().count(),
            MAX_ERROR_CHARS + 1
        );
        assert_eq!(brief(&anyhow::anyhow!("short"), Language::German), "short");
    }

    #[test]
    fn errors_of_the_settings_fit_in_every_language() {
        let file = || "/a/long/path/to/the/folder/of/the/user/relay.env".repeat(4);
        let refused = |message| {
            Error::new(std::io::Error::from(std::io::ErrorKind::PermissionDenied)).context(message)
        };
        let setting = |name: &str| name.to_owned();
        let errors = [
            Error::new(Message::TokensInvalid {
                first: setting("FLIPPER_MCP_DEVICE_TOKEN"),
                second: setting("FLIPPER_MCP_CLIENT_TOKEN"),
            }),
            Error::new(Message::NetworkAddress {
                setting: setting("FLIPPER_MCP_ALLOW_NETWORK_BIND=true"),
            }),
            Error::new(Message::SettingsNotPrivate { file: file() }),
            refused(Message::SettingsNotOpened { file: file() }),
            refused(Message::SettingsNotWritten { file: file() }),
        ];
        for (error, language) in errors
            .iter()
            .flat_map(|error| Language::ALL.map(|language| (error, language)))
        {
            let text = brief(error, language);
            assert!(!text.contains('…'), "{text}");
        }
    }

    #[test]
    fn automatic_follows_the_system_and_names_the_active_language() {
        let file = SettingsFile::new("automatic", "");
        let mut setting = file.start(&["it-IT", "de-AT", "fr-FR"]);
        let german = view(&setting);
        assert_eq!(german.automatic, "Automatisch (Deutsch)");
        assert_eq!(german.status, "Läuft auf 127.0.0.1:9090");
        assert_eq!((german.choice, german.rtl), (None, false));

        assert!(setting.follow(&tags(&["ar-EG"])));
        assert!(!setting.follow(&tags(&["ar-SA"])), "still Arabic");
        let arabic = view(&setting);
        assert!(arabic.rtl);
        assert!(arabic.automatic.contains("العربية"));
        assert_eq!(arabic.choice, None);
        assert_eq!(file.text(), "# mine\n", "a detected language is not saved");
    }

    #[test]
    fn an_invalid_setting_means_automatic() {
        let file = SettingsFile::new("invalid", "FLIPPER_MCP_LANGUAGE=klingon\n");
        let setting = file.start(&["tr-TR"]);
        assert_eq!((setting.choice, setting.active), (None, Language::Turkish));
        let unreadable = Source::File(std::env::temp_dir());
        let setting = LanguageSetting::load(unreadable, &tags(&["fr-CA"]));
        assert_eq!((setting.choice, setting.active), (None, Language::French));
    }

    #[test]
    fn a_choice_survives_a_restart_until_automatic_is_chosen() {
        let file = SettingsFile::new("choice", "");
        file.start(&["de-DE"])
            .choose(Some(Language::English), &tags(&["de-DE"]));
        assert_eq!(file.start(&["de-DE"]).active, Language::English);

        file.start(&["de-DE"])
            .choose(Some(Language::French), &tags(&["de-DE"]));
        let mut setting = file.start(&["de-DE"]);
        assert_eq!(setting.active, Language::French);
        assert_eq!(view(&setting).automatic, "Automatique");
        assert!(!setting.follow(&tags(&["tr-TR"])), "French is a choice");

        setting.choose(None, &tags(&["tr-TR"]));
        assert_eq!(view(&setting).automatic, "Otomatik (Türkçe)");
        assert_eq!(file.text(), "# mine\n");
        let restarted = file.start(&["tr-TR"]);
        assert_eq!(
            (restarted.choice, restarted.active),
            (None, Language::Turkish)
        );
    }

    #[test]
    fn switching_to_arabic_and_back_restores_the_menu() {
        let file = SettingsFile::new("switch", "");
        let system = tags(&["en-US"]);
        let mut setting = file.start(&["en-US"]);
        setting.choose(Some(Language::English), &system);
        let before = view(&setting);
        setting.choose(Some(Language::Arabic), &system);
        let arabic = view(&setting);
        assert!(arabic.rtl && !before.rtl);
        assert!(
            arabic.status.contains("\u{2068}127.0.0.1:9090\u{2069}"),
            "the address keeps its order: {}",
            arabic.status
        );
        assert_eq!(arabic.can_restart, before.can_restart);
        setting.choose(Some(Language::English), &system);
        assert_eq!(view(&setting), before);
    }

    #[test]
    fn a_failed_save_is_shown_and_tried_again() {
        let file = SettingsFile::new("failed", "");
        let mut setting = file.start(&["en-US"]);
        std::fs::remove_file(&file.0).unwrap();
        setting.choose(Some(Language::German), &tags(&["en-US"]));
        let german = view(&setting);
        assert_eq!(german.choice, Some(Language::German), "applies until Quit");
        assert_eq!(german.restart, "Neu starten");
        let notice = german.not_saved.unwrap();
        assert!(
            notice.starts_with("Sprache nicht gespeichert: ")
                && notice.contains("Die Datei gibt es nicht"),
            "{notice}"
        );
        assert_eq!(file.start(&["en-US"]).active, Language::English);

        std::fs::write(&file.0, "").unwrap();
        setting.reload(&tags(&["en-US"]));
        assert_eq!(view(&setting).not_saved, None);
        assert_eq!(file.start(&["en-US"]).active, Language::German);
    }

    #[test]
    fn the_menu_offers_start_only_while_no_relay_runs() {
        let file = SettingsFile::new("start", "");
        let setting = file.start(&["en-US"]);
        let bind = ([127, 0, 0, 1], 9090).into();
        let error = || Error::new(Message::TokensEqual);
        let running = View::new(&Status::Running(bind), &setting);
        assert_eq!((running.light, &*running.title), (Light::Green, "Running"));
        assert_eq!(running.details, ["127.0.0.1:9090"]);
        assert_eq!((&*running.restart, running.can_restart), ("Restart", true));

        let refused = Status::RestartRefused {
            bind,
            error: error(),
        };
        let refused = View::new(&refused, &setting);
        assert_eq!((refused.light, &*refused.title), (Light::Yellow, "Running"));
        assert_eq!(
            refused.details,
            [
                "127.0.0.1:9090",
                "Restart refused: Client and device tokens must differ"
            ]
        );
        assert_eq!(refused.restart, "Restart");

        let failed = View::new(&Status::Failed(error()), &setting);
        assert_eq!((failed.light, &*failed.title), (Light::Red, "Stopped"));
        assert_eq!((&*failed.restart, failed.can_restart), ("Start", true));
        assert!(!failed.running);
    }

    #[test]
    fn every_state_of_the_relay_has_a_text_in_every_language() {
        let file = SettingsFile::new("states", "");
        let mut setting = file.start(&[]);
        let bind = ([127, 0, 0, 1], 9090).into();
        let error = || Error::new(Message::TokensEqual);
        for language in Language::ALL {
            setting.choose(Some(language), &[]);
            let texts = [
                Status::Starting,
                Status::Running(bind),
                Status::Restarting,
                Status::RestartRefused {
                    bind,
                    error: error(),
                },
                Status::Failed(error()),
                Status::Stopping,
                Status::Stopped,
            ]
            .map(|status| View::new(&status, &setting))
            .map(|view| {
                assert!(view.tooltip.contains(APP_NAME) && view.tooltip.contains(&view.status));
                assert_eq!(view.running, view.light != Light::Red && view.can_restart);
                assert!(!view.title.is_empty());
                assert!(view.about.contains(APP_NAME));
                view.status
            });
            assert!(texts[3].contains("127.0.0.1:9090"));
            for index in [3, 4] {
                assert!(texts[index].contains(&Message::TokensEqual.text(language)));
            }
        }
    }
}
