//! With the `tray` feature on macOS, bundles the release notes of this version for the About window:
//! only its own section of the local CHANGELOG.md, without Git and without a network.
#[cfg(feature = "tray")]
#[path = "src/changelog.rs"]
mod changelog;
#[cfg(feature = "tray")]
#[path = "src/notes.rs"]
mod notes;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(feature = "tray")]
    bundle_notes();
}

/// Writes `null` when there are no notes; the window then says so.
#[cfg(feature = "tray")]
fn bundle_notes() {
    use std::{env, fs, path::PathBuf};
    let cargo = |name| env::var(name).unwrap_or_else(|_| panic!("Cargo did not set {name}"));
    if cargo("CARGO_CFG_TARGET_OS") != "macos" {
        return;
    }
    let source = PathBuf::from(cargo("CARGO_MANIFEST_DIR")).join("../CHANGELOG.md");
    println!("cargo::rerun-if-changed={}", source.display());
    let version = cargo("CARGO_PKG_VERSION");
    let notes = fs::read_to_string(&source)
        .map_err(|error| format!("it cannot be read: {error}"))
        .and_then(|markdown| changelog::select(&markdown, &version))
        .inspect_err(|reason| {
            println!("cargo::warning=No notes from CHANGELOG.md in the About window: {reason}");
        })
        .ok();
    let bundle = PathBuf::from(cargo("OUT_DIR")).join("notes.json");
    let json = serde_json::to_string(&notes).expect("notes are plain data");
    fs::write(&bundle, json).unwrap_or_else(|error| panic!("{}: {error}", bundle.display()));
}
