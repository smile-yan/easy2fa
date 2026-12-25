//! Desktop entry point for macOS / Linux / Windows / iOS.
//! (Android uses the `android_main` entry in `lib.rs`.)

mod app;

use std::path::PathBuf;

use app::Easy2FaApp;

fn desktop_vault_path() -> PathBuf {
    let file = easy2fa_core::DEFAULT_VAULT_FILE;
    #[cfg(target_os = "ios")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("easy2fa")
            .join(file);
    }
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("easy2fa").join(file);
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join("easy2fa").join(file);
    }
    std::env::var_os("HOME")
        .map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("easy2fa")
                .join(file)
        })
        .unwrap_or_else(|| PathBuf::from(file))
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([480.0, 760.0])
            .with_min_inner_size([320.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "easy2fa",
        options,
        Box::new(|_cc| Ok(Box::new(Easy2FaApp::new(desktop_vault_path())))),
    )
}
