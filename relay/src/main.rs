//! Flipper MCP relay. Headless by default; builds with the `tray` feature add `--tray`, a desktop
//! tray with Restart and Quit. Both modes share the same graceful stop and restart logic. Opened as
//! `Flipper MCP.app`, the program shows the tray without any argument.
use anyhow::{Context, Result, bail};
use flipper_mcp_relay::{
    APP_NAME,
    service::{Signal, Signals, Source, Supervisor},
};
use std::{ffi::OsString, path::PathBuf, process::ExitCode};

#[cfg(all(feature = "tray", target_os = "macos"))]
mod app;
#[cfg(feature = "tray")]
mod desktop;
#[cfg(feature = "tray")]
mod tray;

const USAGE: &str = "\
Usage: flipper-mcp-relay [--env-file PATH] [--tray]

Authenticated single-device relay for Flipper MCP.

Options:
  --env-file PATH  Read settings from a private KEY=VALUE file (see config/relay.env.example)
                   instead of the process environment. Re-read on every restart.
  --tray           Run with a desktop tray: status, Restart and Quit (builds with `tray` only).
  -h, --help       Print this help.
  -V, --version    Print the version.

Signals: SIGINT/SIGTERM stop gracefully; SIGHUP reloads settings and restarts.";

struct Options {
    source: Source,
    tray: bool,
}

/// `None` means the request was fully answered (help or version).
fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Option<Options>> {
    let mut args = args.into_iter();
    let mut options = Options {
        source: Source::Environment,
        tray: false,
    };
    let mut env_file = None;
    while let Some(arg) = args.next() {
        let Some(arg) = arg.to_str() else {
            bail!("Arguments must be valid UTF-8\n\n{USAGE}");
        };
        match arg {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("flipper-mcp-relay {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--tray" => options.tray = true,
            "--env-file" => {
                let path = args.next().context("--env-file needs a PATH")?;
                anyhow::ensure!(env_file.is_none(), "--env-file was given twice");
                env_file = Some(PathBuf::from(path));
            }
            other => bail!("Unknown argument {other:?}\n\n{USAGE}"),
        }
    }
    if let Some(path) = env_file {
        options.source = Source::File(path);
    }
    Ok(Some(options))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let Some(options) = parse(std::env::args_os().skip(1))? else {
        return Ok(());
    };
    tracing_subscriber::fmt()
        .with_env_filter("flipper_mcp_relay=info")
        .init();
    #[cfg(all(feature = "tray", target_os = "macos"))]
    if std::env::args_os().len() <= 1 && app::is_bundled() {
        return app::run();
    }
    if options.tray {
        return run_tray(options.source);
    }
    tokio::runtime::Runtime::new()
        .context("Cannot start the async runtime")?
        .block_on(run_headless(options.source))
}

async fn run_headless(source: Source) -> Result<()> {
    let mut signals = Signals::new().context("Cannot install signal handlers")?;
    let mut supervisor = Supervisor::new(source);
    let bind = supervisor.restart().await?;
    tracing::info!(%bind, version = env!("CARGO_PKG_VERSION"), "{APP_NAME} relay listening; single-device mode");
    loop {
        match signals.next().await {
            Signal::Stop => break,
            Signal::Restart => match supervisor.restart().await {
                Ok(bind) => tracing::info!(%bind, "Relay restarted with reloaded settings"),
                Err(error) if supervisor.bind().is_some() => {
                    tracing::error!(
                        "Restart refused; the relay keeps its previous settings: {error:#}"
                    );
                }
                Err(error) => return Err(error.context("Restart failed; the relay is stopped")),
            },
        }
    }
    tracing::info!("Stopping: the admitted request, if any, finishes first");
    supervisor.stop().await;
    Ok(())
}

#[cfg(feature = "tray")]
fn run_tray(source: Source) -> Result<()> {
    tray::run(source, None)
}

#[cfg(not(feature = "tray"))]
fn run_tray(_: Source) -> Result<()> {
    bail!("This build has no tray; rebuild with `--features tray`, or run without --tray")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_modes_and_rejects_ambiguity() {
        let options = parse(args(&[])).unwrap().unwrap();
        assert!(!options.tray && matches!(options.source, Source::Environment));
        let options = parse(args(&["--tray", "--env-file", "relay.env"]))
            .unwrap()
            .unwrap();
        assert!(options.tray);
        assert!(matches!(options.source, Source::File(path) if path.as_os_str() == "relay.env"));
        assert!(parse(args(&["--env-file"])).is_err());
        assert!(parse(args(&["--env-file", "a", "--env-file", "b"])).is_err());
        assert!(parse(args(&["--serve-anything"])).is_err());
    }
}
