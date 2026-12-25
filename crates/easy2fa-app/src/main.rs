//! Native entry points for macOS / Linux / Windows / Android / iOS.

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

#[cfg(not(target_os = "android"))]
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

/// Android NativeActivity entry point.
///
/// Build with `--no-default-features --features android` for `aarch64-linux-android`.
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    let path = app
        .internal_data_path()
        .map(|dir| dir.join(easy2fa_core::DEFAULT_VAULT_FILE))
        .unwrap_or_else(|_| PathBuf::from(easy2fa_core::DEFAULT_VAULT_FILE));
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "easy2fa",
        options,
        Box::new(|_cc| Ok(Box::new(Easy2FaApp::new(path)))),
    );
}
