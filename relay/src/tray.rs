//! Desktop tray: a status line, Restart and Quit. The tray owns the main thread (macOS requires
//! it); the relay runs on a Tokio runtime and reports its state back through the event loop.
//!
//! Restart re-reads settings and keeps the running relay when they are invalid. Restart and Quit
//! both stop gracefully: new work is refused, the admitted request finishes, then the tunnel
//! closes. Nothing is cancelled early or retried. A quit request from macOS (logout, another
//! program) stops the relay the same way.
use anyhow::{Context, Result, ensure};
use flipper_mcp_relay::{
    APP_ID, APP_NAME,
    service::{Signal, Signals, Source, Supervisor},
};
use std::{net::SocketAddr, sync::Arc};
use tokio::{runtime::Runtime, sync::mpsc, task::JoinHandle};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use winit::{
    application::ApplicationHandler,
    event::{StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    window::WindowId,
};

const ICON_PNG: &[u8] = include_bytes!("../../assets/flipper.png");
const OPEN_SETTINGS: &str = "open-settings";
const RESTART: &str = "restart";
const QUIT: &str = "quit";
const MAX_STATUS_CHARS: usize = 120;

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
        error: String,
    },
    Failed(String),
    Stopping,
    Stopped,
}

enum UserEvent {
    Menu(MenuEvent),
    Status(Status),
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

    let runtime = Runtime::new().context("Cannot start the async runtime")?;
    let (commands, receiver) = mpsc::channel(4);
    let relay = runtime.spawn(supervise(source, receiver, proxy));
    let mut app = TrayApp {
        runtime,
        relay: Some(relay),
        commands: Some(commands),
        open_settings,
        ui: None,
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
                report(Status::Restarting);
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
            Status::RestartRefused {
                bind,
                error: brief(&error),
            }
        }
        (Err(error), None) => {
            tracing::error!("The relay is not running: {error:#}");
            Status::Failed(brief(&error))
        }
    }
}

/// One menu line. Errors name settings and addresses, never token values.
fn brief(error: &anyhow::Error) -> String {
    let text = format!("{error:#}");
    match text.char_indices().nth(MAX_STATUS_CHARS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

struct TrayApp {
    runtime: Runtime,
    relay: Option<JoinHandle<()>>,
    commands: Option<mpsc::Sender<Command>>,
    open_settings: Option<OpenSettings>,
    ui: Option<Ui>,
    failure: Option<anyhow::Error>,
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

    /// Waits until the relay has stopped. After the first call there is nothing left to do.
    fn stop_relay(&mut self) {
        // A closed command channel makes the relay stop, whatever ended the loop.
        self.commands = None;
        if let Some(relay) = self.relay.take()
            && let Err(error) = self.runtime.block_on(relay)
        {
            let error = anyhow::Error::new(error).context("The relay task failed while stopping");
            self.failure.get_or_insert(error);
        }
    }
}

impl ApplicationHandler<UserEvent> for TrayApp {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        // macOS: the tray must be created once the loop runs, not before.
        if cause == StartCause::Init {
            match Ui::new(self.open_settings.is_some()) {
                Ok(ui) => self.ui = Some(ui),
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
            UserEvent::Menu(event) if event.id == QUIT => self.send(event_loop, Command::Quit),
            UserEvent::Menu(_) => {}
            UserEvent::Status(Status::Stopped) => event_loop.exit(),
            UserEvent::Status(status) => {
                if let Some(ui) = &self.ui {
                    ui.show(&status);
                }
            }
        }
    }

    /// When macOS ends the app, the process is gone right after this call and `run` never returns.
    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.stop_relay();
    }
}

struct Ui {
    tray: TrayIcon,
    status: MenuItem,
    restart: MenuItem,
    quit: MenuItem,
}

impl Ui {
    fn new(settings_item: bool) -> Result<Self> {
        let status = MenuItem::with_id("status", "Starting…", false, None);
        let restart = MenuItem::with_id(RESTART, "Restart", false, None);
        let quit = MenuItem::with_id(QUIT, format!("Quit {APP_NAME}"), true, None);
        let menu = Menu::with_items(&[&status, &PredefinedMenuItem::separator()])?;
        if settings_item {
            menu.append(&MenuItem::with_id(
                OPEN_SETTINGS,
                "Open settings file",
                true,
                None,
            ))?;
        }
        menu.append_items(&[&restart, &quit])?;
        let (rgba, width, height) = decode_icon()?;
        let tray = TrayIconBuilder::new()
            .with_id(APP_ID)
            .with_icon(Icon::from_rgba(rgba, width, height)?)
            .with_tooltip(APP_NAME)
            .with_menu(Box::new(menu))
            .build()?;
        Ok(Self {
            tray,
            status,
            restart,
            quit,
        })
    }

    fn show(&self, status: &Status) {
        let (text, can_restart, can_quit) = match status {
            Status::Starting => ("Starting…".to_owned(), false, true),
            Status::Running(bind) => (format!("Running on {bind}"), true, true),
            Status::Restarting => ("Restarting…".to_owned(), false, true),
            Status::RestartRefused { bind, error } => (
                format!("Still on {bind}; restart refused: {error}"),
                true,
                true,
            ),
            Status::Failed(error) => (format!("Stopped: {error}"), true, true),
            Status::Stopping => ("Stopping…".to_owned(), false, false),
            Status::Stopped => ("Stopped".to_owned(), false, false),
        };
        self.status.set_text(&text);
        self.restart.set_enabled(can_restart);
        self.quit.set_enabled(can_quit);
        let _ = self.tray.set_tooltip(Some(format!("{APP_NAME}: {text}")));
    }
}

/// The project icon as 8-bit RGBA.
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
    fn project_icon_decodes_to_square_rgba() {
        let (rgba, width, height) = decode_icon().unwrap();
        assert_eq!((width, height), (256, 256));
        assert_eq!(rgba.len(), 256 * 256 * 4);
    }

    #[test]
    fn status_lines_are_bounded() {
        let long = anyhow::anyhow!("{}", "x".repeat(500));
        assert_eq!(brief(&long).chars().count(), MAX_STATUS_CHARS + 1);
        assert_eq!(brief(&anyhow::anyhow!("short")), "short");
    }
}
