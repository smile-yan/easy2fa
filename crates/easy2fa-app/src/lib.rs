//! Android NativeActivity entry point.
//!
//! Built as a `cdylib` (`libeasy2fa_app.so`) with
//! `--no-default-features --features android` and packaged into the APK by
//! `mobile/android`.
#![cfg(target_os = "android")]

mod app;

use std::path::PathBuf;

use app::Easy2FaApp;

#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    easy2fa_scan::set_android_context(app.vm_as_ptr(), app.activity_as_ptr());

    let path = app
        .internal_data_path()
        .map(|dir| dir.join(easy2fa_core::DEFAULT_VAULT_FILE))
        .unwrap_or_else(|| PathBuf::from(easy2fa_core::DEFAULT_VAULT_FILE));
    let mut ui = Easy2FaApp::new(path);
    ui.set_android_app(app.clone());
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };
    let _ = eframe::run_native("easy2fa", options, Box::new(move |_cc| Ok(Box::new(ui))));
}
