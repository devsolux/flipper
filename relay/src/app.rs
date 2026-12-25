//! `Flipper MCP.app`: the relay opened from inside a macOS app bundle. It shows the menu and reads
//! its settings from one fixed file, which it creates from the example when it is missing.
use crate::tray;
use anyhow::{Context, Result, ensure};
use flipper_mcp_relay::{APP_ID, service::Source};
use std::{
    fs::{DirBuilder, OpenOptions},
    io::{ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
};

/// Holds placeholders instead of tokens, so the relay names what is missing until they are filled in.
const EXAMPLE: &str = include_str!("../../config/relay.env.example");

/// Whether this program was started as `Name.app/Contents/MacOS/program`. A link to it from
/// elsewhere is command line use.
pub fn is_bundled() -> bool {
    std::env::current_exe().is_ok_and(|program| in_bundle(&program))
}

fn in_bundle(program: &Path) -> bool {
    program
        .parent()
        .filter(|folder| folder.ends_with("Contents/MacOS"))
        .and_then(|folder| folder.ancestors().nth(2))
        .is_some_and(|bundle| {
            bundle
                .extension()
                .is_some_and(|extension| extension == "app")
        })
}

pub fn run() -> Result<()> {
    let home = std::env::home_dir().context("This user has no home folder")?;
    let settings = settings_file(&home);
    // The menu reports it too, because the relay then cannot open the file.
    if let Err(error) = create_missing(&settings) {
        tracing::error!("{error:#}");
    }
    let source = Source::File(settings.clone());
    tray::run(source, Some(Box::new(move || open(settings.clone()))))
}

fn settings_file(home: &Path) -> PathBuf {
    home.join("Library/Application Support")
        .join(APP_ID)
        .join("relay.env")
}

/// Never changes an existing file. A new one is private from the start, because it will hold tokens.
fn create_missing(path: &Path) -> Result<()> {
    let shown = path.display();
    let folder = path.parent().context("The settings file has no folder")?;
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
        .with_context(|| format!("Cannot create {}", folder.display()))?;
    let mut file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
    {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => return Ok(()),
        file => file.with_context(|| format!("Cannot create settings file {shown}"))?,
    };
    file.write_all(EXAMPLE.as_bytes())
        .inspect_err(|_| {
            // Half an example would never be completed by the next start.
            let _ = std::fs::remove_file(path);
        })
        .with_context(|| format!("Cannot write settings file {shown}"))
}

/// Opens the settings in the user's text editor, off the main thread, which owns the menu.
fn open(settings: PathBuf) {
    std::thread::spawn(move || {
        let opened = create_missing(&settings).and_then(|()| {
            let status = Command::new("/usr/bin/open")
                .arg("-t")
                .arg(&settings)
                .status()?;
            ensure!(status.success(), "open ended with {status}");
            Ok(())
        });
        if let Err(error) = opened {
            tracing::error!("Cannot open the settings file: {error:#}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use flipper_mcp_relay::service::Settings;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn only_a_program_inside_an_app_bundle_opens_the_menu() {
        for (program, expected) in [
            ("/Applications/Flipper MCP.app/Contents/MacOS/relay", true),
            ("/usr/local/bin/flipper-mcp-relay", false),
            ("/src/flipper/target/release/flipper-mcp-relay", false),
            (
                "/Applications/Flipper MCP.app/Contents/Resources/relay",
                false,
            ),
            ("/Applications/Flipper MCP/Contents/MacOS/relay", false),
            ("relay", false),
        ] {
            assert_eq!(in_bundle(Path::new(program)), expected, "{program}");
        }
        assert!(!is_bundled());
    }

    #[test]
    fn a_missing_settings_file_is_created_private_and_kept_afterwards() {
        let home = std::env::temp_dir().join(format!("flipper-mcp-app-{}", std::process::id()));
        let path = settings_file(&home);
        assert!(path.ends_with("Library/Application Support/com.devsolux.flipper/relay.env"));
        create_missing(&path).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);

        // The untouched example names both settings that need a value.
        let error = Settings::load(&Source::File(path.clone())).err().unwrap();
        let error = format!("{error:#}");
        for key in ["FLIPPER_MCP_DEVICE_TOKEN", "FLIPPER_MCP_CLIENT_TOKEN"] {
            assert!(error.contains(key), "{error}");
        }

        std::fs::write(&path, "edited").unwrap();
        create_missing(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "edited");
        std::fs::remove_dir_all(home).unwrap();
    }
}
