//! Shared egui UI for desktop, Android and iOS.

use std::path::PathBuf;
use std::time::Duration;

use easy2fa_core::{Vault, build_uri, now};
use easy2fa_scan::{ScanStatus, Scanner};
use eframe::egui::{self, Color32, RichText, TextEdit};

/// State for an active camera scan session inside the egui UI.
struct ScanUi {
    scanner: Scanner,
    texture: Option<egui::TextureHandle>,
    last_seq: u64,
    decoded_seen: usize,
    error: Option<String>,
}

pub struct Easy2FaApp {
    vault_path: PathBuf,
    vault: Option<Vault>,
    error: Option<String>,
    notice: Option<String>,
    search: String,
    show_add: bool,
    uri_input: String,
    show_backup: bool,
    backup_text: String,
    confirm_delete: Option<String>,
    scan: Option<ScanUi>,
    #[cfg(target_os = "android")]
    android_app: Option<winit::platform::android::activity::AndroidApp>,
}

impl Easy2FaApp {
    pub fn new(vault_path: PathBuf) -> Self {
        let mut app = Self {
            vault_path,
            vault: None,
            error: None,
            notice: None,
            search: String::new(),
            show_add: false,
            uri_input: String::new(),
            show_backup: false,
            backup_text: String::new(),
            confirm_delete: None,
            scan: None,
            #[cfg(target_os = "android")]
            android_app: None,
        };
        app.load_vault();
        app
    }

    /// Open the vault on disk, creating it automatically when missing.
    fn load_vault(&mut self) {
        match Vault::open_or_create(&self.vault_path) {
            Ok(vault) => {
                self.vault = Some(vault);
                self.error = None;
            }
            Err(err) => {
                self.vault = None;
                self.error = Some(err.to_string());
            }
        }
    }

    fn persist(&mut self) {
        if let Some(vault) = &self.vault
            && let Err(err) = vault.save()
        {
            self.error = Some(format!("Failed to save vault: {err}"));
        }
    }

    fn set_notice(&mut self, message: impl Into<String>) {
        self.notice = Some(message.into());
        self.error = None;
    }
}

impl eframe::App for Easy2FaApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Repaint quickly while scanning for a smooth preview, otherwise twice
        // per second so countdowns stay accurate.
        let interval = if self.scan.is_some() {
            Duration::from_millis(40)
        } else {
            Duration::from_millis(500)
        };
        ctx.request_repaint_after(interval);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let narrow = ui.available_width() < 520.0;
        if narrow {
            ui.style_mut()
                .text_styles
                .insert(egui::TextStyle::Small, egui::FontId::proportional(14.0));
        }

        egui::CentralPanel::default().show(ui, |ui| {
            if self.vault.is_none() {
                self.draw_error_screen(ui);
            } else {
                self.draw_main(ui, narrow);
            }
        });
    }
}

impl Easy2FaApp {
    fn draw_error_screen(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            ui.label(RichText::new("easy2fa").size(32.0).strong());
            ui.label("Cross-platform two-factor authenticator");
            ui.add_space(24.0);
            ui.label("Could not open vault");
            if let Some(error) = &self.error {
                ui.add_space(8.0);
                ui.colored_label(Color32::RED, error);
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("Vault: {}", self.vault_path.display()))
                    .small()
                    .weak(),
            );
            ui.add_space(12.0);
            if ui.button("Retry").clicked() {
                self.load_vault();
            }
        });
    }

    fn draw_main(&mut self, ui: &mut egui::Ui, narrow: bool) {
        if self.scan.is_some() {
            self.draw_scan_view(ui);
            return;
        }

        self.draw_toolbar(ui, narrow);

        if let Some(error) = self.error.clone() {
            ui.colored_label(Color32::RED, error);
        }
        if let Some(notice) = self.notice.clone() {
            ui.label(RichText::new(notice).color(Color32::LIGHT_BLUE));
        }

        if self.show_add {
            self.draw_add_dialog(ui, narrow);
        }
        if self.show_backup {
            self.draw_backup_dialog(ui, narrow);
        }

        ui.separator();
        let timestamp = now();
        let accounts = self
            .vault
            .as_ref()
            .map(|v| v.accounts().to_vec())
            .unwrap_or_default();
        let needle = self.search.to_lowercase();
        let visible: Vec<_> = accounts
            .iter()
            .filter(|a| {
                needle.is_empty()
                    || a.display_name().to_lowercase().contains(&needle)
                    || a.issuer.to_lowercase().contains(&needle)
                    || a.label.to_lowercase().contains(&needle)
            })
            .collect();

        if visible.is_empty() {
            ui.add_space(32.0);
            ui.vertical_centered(|ui| {
                ui.label(if accounts.is_empty() {
                    "No accounts yet. Tap “Add account” or paste an otpauth:// URI."
                } else {
                    "No matching accounts"
                });
            });
            return;
        }

        egui::ScrollArea::vertical().show(ui, |ui| {
            for account in visible {
                let id = account.id.clone();
                let code = account.otp.code(timestamp).ok();
                let confirm = self.confirm_delete.as_deref() == Some(id.as_str());

                egui::Frame::new()
                    .inner_margin(10.0)
                    .corner_radius(8.0)
                    .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                    .show(ui, |ui| {
                        if narrow {
                            ui.horizontal(|ui| {
                                ui.strong(&account.issuer);
                                ui.label(&account.label);
                            });
                            ui.label(
                                RichText::new(format!(
                                    "{} · {}",
                                    account.kind_name(),
                                    account.otp.algorithm.as_str()
                                ))
                                .small()
                                .weak(),
                            );
                            if let Some(code) = &code {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&code.value)
                                            .size(28.0)
                                            .monospace()
                                            .strong()
                                            .color(Color32::from_rgb(52, 199, 123)),
                                    );
                                    if let Some(remaining) = code.remaining {
                                        let period = account.otp.kind.period().unwrap_or(30);
                                        ui.add(
                                            egui::ProgressBar::new(
                                                remaining as f32 / period as f32,
                                            )
                                            .desired_width(60.0)
                                            .text(format!("{remaining}s")),
                                        );
                                    }
                                });
                            }
                            ui.horizontal(|ui| {
                                if ui
                                    .add_sized([80.0, 34.0], egui::Button::new("Copy"))
                                    .clicked()
                                {
                                    self.copy_code(&id, ctx_clone(ui));
                                }
                                if confirm {
                                    if ui.button("Confirm delete?").clicked() {
                                        self.delete_account(&id);
                                    }
                                    if ui.button("Cancel").clicked() {
                                        self.confirm_delete = None;
                                    }
                                } else if ui.button("Delete").clicked() {
                                    self.confirm_delete = Some(id.clone());
                                }
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_min_width(220.0);
                                    ui.strong(&account.issuer);
                                    ui.label(&account.label);
                                    ui.label(
                                        RichText::new(format!(
                                            "{} · {} · {} digits",
                                            account.kind_name(),
                                            account.otp.algorithm.as_str(),
                                            account.otp.digits
                                        ))
                                        .small()
                                        .weak(),
                                    );
                                });
                                if let Some(code) = &code {
                                    ui.label(
                                        RichText::new(&code.value)
                                            .size(26.0)
                                            .monospace()
                                            .strong()
                                            .color(Color32::from_rgb(52, 199, 123)),
                                    );
                                    if let Some(remaining) = code.remaining {
                                        let period = account.otp.kind.period().unwrap_or(30);
                                        ui.add(
                                            egui::ProgressBar::new(
                                                remaining as f32 / period as f32,
                                            )
                                            .desired_width(80.0)
                                            .text(format!("{remaining}s")),
                                        );
                                    }
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if confirm {
                                            if ui.button("Confirm?").clicked() {
                                                self.delete_account(&id);
                                            }
                                            if ui.button("Cancel").clicked() {
                                                self.confirm_delete = None;
                                            }
                                        } else {
                                            if ui
                                                .add_sized([70.0, 32.0], egui::Button::new("Copy"))
                                                .clicked()
                                            {
                                                self.copy_code(&id, ctx_clone(ui));
                                            }
                                            if ui.button("✕").clicked() {
                                                self.confirm_delete = Some(id.clone());
                                            }
                                        }
                                    },
                                );
                            });
                        }
                    });
                ui.add_space(4.0);
            }
        });
    }

    fn draw_toolbar(&mut self, ui: &mut egui::Ui, narrow: bool) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("easy2fa").size(20.0).strong());
            if narrow {
                if ui.button("Scan QR").clicked() {
                    self.start_scan();
                }
                if ui.button("Add").clicked() {
                    self.show_add = !self.show_add;
                }
            } else {
                ui.add_space(12.0);
                ui.label("Search");
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .hint_text("Filter accounts")
                        .desired_width(180.0),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Backup").clicked() {
                        self.show_backup = !self.show_backup;
                    }
                    if ui.button("＋ Add account").clicked() {
                        self.show_add = !self.show_add;
                    }
                    if ui.button("Scan QR").clicked() {
                        self.start_scan();
                    }
                });
            }
        });
        if narrow {
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .hint_text("Search")
                        .desired_width(ui.available_width() - 60.0),
                );
                if ui.button("Backup").clicked() {
                    self.show_backup = !self.show_backup;
                }
            });
        }
    }

    fn draw_add_dialog(&mut self, ui: &mut egui::Ui, narrow: bool) {
        ui.group(|ui| {
            ui.strong("Add account");
            ui.label("Paste an otpauth:// or steam:// URI:");
            let width = if narrow { ui.available_width() } else { 420.0 };
            let response = ui.add(
                TextEdit::multiline(&mut self.uri_input)
                    .hint_text("otpauth://totp/GitHub:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub")
                    .desired_width(width)
                    .desired_rows(2),
            );
            ui.horizontal(|ui| {
                if ui
                    .add_sized([90.0, 32.0], egui::Button::new("Add"))
                    .clicked()
                    || (response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    let text = self.uri_input.clone();
                    if let Some(vault) = self.vault.as_mut() {
                        match vault.import_uris(&text) {
                            Ok(count) => {
                                self.persist();
                                self.set_notice(format!("Added {count} account(s)"));
                                self.uri_input.clear();
                                self.show_add = false;
                            }
                            Err(err) => self.error = Some(err.to_string()),
                        }
                    }
                }
                if ui.button("Cancel").clicked() {
                    self.show_add = false;
                    self.uri_input.clear();
                }
            });
        });
    }

    fn draw_backup_dialog(&mut self, ui: &mut egui::Ui, narrow: bool) {
        ui.group(|ui| {
            ui.strong("Backup & restore (otpauth:// URIs)");
            ui.label("These URIs contain unencrypted secrets — keep them safe.");
            let width = if narrow { ui.available_width() } else { 500.0 };
            if self.backup_text.is_empty()
                && let Some(vault) = &self.vault
                && let Ok(uris) = vault.export_uris()
            {
                self.backup_text = uris.join("\n");
            }
            ui.add(
                TextEdit::multiline(&mut self.backup_text)
                    .desired_width(width)
                    .desired_rows(4),
            );
            ui.horizontal(|ui| {
                if ui.button("Copy all").clicked() {
                    ui.ctx().copy_text(self.backup_text.clone());
                    self.set_notice("Backup URIs copied to clipboard");
                }
                if ui.button("Import pasted URIs").clicked() {
                    let text = self.backup_text.clone();
                    if let Some(vault) = self.vault.as_mut() {
                        match vault.import_uris(&text) {
                            Ok(count) => {
                                self.persist();
                                self.set_notice(format!("Imported {count} account(s)"));
                                self.backup_text.clear();
                            }
                            Err(err) => self.error = Some(err.to_string()),
                        }
                    }
                }
                if ui.button("Close").clicked() {
                    self.show_backup = false;
                    self.backup_text.clear();
                }
            });
        });
    }

    /// Attach the Android activity handle needed to schedule permission prompts.
    #[cfg(target_os = "android")]
    pub fn set_android_app(&mut self, app: winit::platform::android::activity::AndroidApp) {
        self.android_app = Some(app);
    }

    fn request_camera_permission_now(&mut self) {
        #[cfg(target_os = "android")]
        if let Some(app) = &self.android_app {
            app.run_on_java_main_thread(Box::new(|| {
                easy2fa_scan::request_camera_permission();
            }));
        }
        #[cfg(target_os = "ios")]
        easy2fa_scan::request_camera_permission();
    }

    fn start_scan(&mut self) {
        self.error = None;
        self.notice = None;
        self.show_add = false;
        self.show_backup = false;
        self.confirm_delete = None;
        if self.scan.is_some() {
            return;
        }
        match Scanner::start(None) {
            Ok(scanner) => {
                self.scan = Some(ScanUi {
                    scanner,
                    texture: None,
                    last_seq: 0,
                    decoded_seen: 0,
                    error: None,
                });
                self.request_camera_permission_now();
            }
            Err(err) => {
                self.error = Some(format!("Could not start the camera: {err}"));
            }
        }
    }

    fn draw_scan_view(&mut self, ui: &mut egui::Ui) {
        let Some(mut scan) = self.scan.take() else {
            return;
        };
        let ctx = ui.ctx().clone();

        let snapshot = scan.scanner.snapshot_after(scan.last_seq);
        if snapshot.frame_seq != scan.last_seq {
            scan.last_seq = snapshot.frame_seq;
            if !snapshot.rgb.is_empty() && snapshot.width > 0 && snapshot.height > 0 {
                let image = egui::ColorImage::from_rgb(
                    [snapshot.width as usize, snapshot.height as usize],
                    &snapshot.rgb,
                );
                match &mut scan.texture {
                    Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
                    None => {
                        scan.texture = Some(ctx.load_texture(
                            "easy2fa-scan-preview",
                            image,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
            }
        }

        let new_payloads: Vec<String> = snapshot
            .decoded
            .iter()
            .skip(scan.decoded_seen)
            .cloned()
            .collect();
        scan.decoded_seen = snapshot.decoded.len();

        let mut added_notice: Option<String> = None;
        let mut changed_vault = false;
        if !new_payloads.is_empty() {
            for payload in &new_payloads {
                let text = payload.trim();
                if text.is_empty() {
                    continue;
                }
                if let Some(vault) = self.vault.as_mut() {
                    match vault.import_uris(text) {
                        Ok(count) if count > 0 => {
                            let start = vault.accounts().len().saturating_sub(count);
                            let names: Vec<String> = vault.accounts()[start..]
                                .iter()
                                .map(|account| account.display_name())
                                .collect();
                            added_notice = Some(if names.len() == 1 {
                                format!("Added {}", names[0])
                            } else {
                                format!("Added {} accounts", names.len())
                            });
                            changed_vault = true;
                            break;
                        }
                        Ok(_) => {}
                        Err(err) => {
                            let lowered = text.to_ascii_lowercase();
                            scan.error = Some(
                                if lowered.starts_with("otpauth://")
                                    || lowered.starts_with("steam://")
                                {
                                    format!("Couldn't add the scanned account: {err}")
                                } else {
                                    "That QR code isn't an easy2fa setup link. Look for an otpauth:// or steam:// QR code.".into()
                                },
                            );
                        }
                    }
                } else {
                    scan.error = Some("Vault is not available".into());
                    break;
                }
            }
        }
        if changed_vault {
            self.persist();
        }
        if let Some(notice) = added_notice {
            self.set_notice(notice);
            drop(scan);
            return;
        }

        let status = snapshot.status.clone();
        let scan_error = scan.error.clone();
        let texture_info = scan
            .texture
            .as_ref()
            .map(|texture| (texture.id(), texture.resolution()));

        let mut allow_clicked = false;
        let mut retry_clicked = false;
        let mut cancel_clicked = false;

        ui.horizontal(|ui| {
            ui.heading("Scan QR code");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_sized([80.0, 34.0], egui::Button::new("Cancel"))
                    .clicked()
                {
                    cancel_clicked = true;
                }
            });
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new("Hold a QR code inside the frame. Accounts are added automatically.")
                .small()
                .weak(),
        );
        ui.add_space(10.0);

        let available = ui.available_size();
        let max_width = available.x.max(160.0);
        let max_height = (available.y - 170.0).max(160.0);
        let aspect = texture_info
            .map(|(_, size)| size[0] as f32 / size[1].max(1) as f32)
            .unwrap_or(4.0 / 3.0);
        let (preview_w, preview_h) = if max_width / max_height > aspect {
            (max_height * aspect, max_height)
        } else {
            (max_width, max_width / aspect)
        };
        let pad = ((max_width - preview_w) / 2.0).max(0.0);
        ui.horizontal(|ui| {
            if pad > 0.0 {
                ui.add_space(pad);
            }
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(preview_w, preview_h), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 14.0, Color32::from_rgb(5, 9, 15));
            if let Some((texture_id, _)) = texture_info {
                painter.image(
                    texture_id,
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                let side = (rect.width().min(rect.height()) * 0.62).max(40.0);
                let scan_rect = egui::Rect::from_center_size(rect.center(), egui::vec2(side, side));
                let dim = Color32::from_rgba_unmultiplied(3, 8, 15, 90);
                painter.rect_filled(
                    egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, scan_rect.min.y)),
                    0.0,
                    dim,
                );
                painter.rect_filled(
                    egui::Rect::from_min_max(egui::pos2(rect.min.x, scan_rect.max.y), rect.max),
                    0.0,
                    dim,
                );
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(rect.min.x, scan_rect.min.y),
                        egui::pos2(scan_rect.min.x, scan_rect.max.y),
                    ),
                    0.0,
                    dim,
                );
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(scan_rect.max.x, scan_rect.min.y),
                        egui::pos2(rect.max.x, scan_rect.max.y),
                    ),
                    0.0,
                    dim,
                );
                let corner_stroke = egui::Stroke::new(3.0, Color32::WHITE);
                let corner_len = (side * 0.14).clamp(14.0, 30.0);
                let corners = [
                    (scan_rect.left_top(), 1.0, 1.0),
                    (scan_rect.right_top(), -1.0, 1.0),
                    (scan_rect.left_bottom(), 1.0, -1.0),
                    (scan_rect.right_bottom(), -1.0, -1.0),
                ];
                for (corner, dx, dy) in corners {
                    painter.line_segment(
                        [corner, corner + egui::vec2(dx * corner_len, 0.0)],
                        corner_stroke,
                    );
                    painter.line_segment(
                        [corner, corner + egui::vec2(0.0, dy * corner_len)],
                        corner_stroke,
                    );
                }
                let phase = (ctx.input(|input| input.time) as f32 * 0.6).fract();
                let sweep_y = scan_rect.min.y + 6.0 + (side - 12.0) * phase;
                painter.line_segment(
                    [
                        egui::pos2(scan_rect.min.x + 8.0, sweep_y),
                        egui::pos2(scan_rect.max.x - 8.0, sweep_y),
                    ],
                    egui::Stroke::new(2.0, Color32::from_rgb(94, 234, 212)),
                );
            } else {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Waiting for camera…",
                    egui::FontId::proportional(14.0),
                    Color32::from_gray(180),
                );
            }
        });
        ui.add_space(12.0);

        match &status {
            ScanStatus::Starting => {
                ui.label("Starting camera…");
            }
            ScanStatus::PermissionNeeded => {
                ui.label("Camera access is needed to scan QR codes.");
                if ui
                    .add_sized(
                        [ui.available_width().min(280.0), 40.0],
                        egui::Button::new("Allow camera access"),
                    )
                    .clicked()
                {
                    allow_clicked = true;
                }
                ui.label(
                    RichText::new(
                        "If no prompt appears, enable Camera for easy2fa in system settings.",
                    )
                    .small()
                    .weak(),
                );
            }
            ScanStatus::Scanning => {
                ui.label("Point the camera at a QR code.");
            }
            ScanStatus::Failed(message) => {
                ui.colored_label(Color32::from_rgb(220, 70, 70), message);
                if ui
                    .add_sized([120.0, 36.0], egui::Button::new("Try again"))
                    .clicked()
                {
                    retry_clicked = true;
                }
            }
        }
        if let Some(error) = &scan_error {
            ui.add_space(6.0);
            ui.colored_label(Color32::from_rgb(240, 130, 70), error);
        }

        if allow_clicked {
            self.request_camera_permission_now();
        }
        let keep = !(cancel_clicked || retry_clicked);
        if keep {
            self.scan = Some(scan);
        } else {
            drop(scan);
            if retry_clicked {
                self.start_scan();
            }
        }
    }

    fn copy_code(&mut self, id: &str, ctx: egui::Context) {
        let Some(vault) = self.vault.as_mut() else {
            return;
        };
        match vault.consume(id, now()) {
            Ok(code) => {
                let value = code.value.clone();
                ctx.copy_text(value.clone());
                if matches!(
                    vault.get(id).map(|a| a.otp.kind),
                    Ok(easy2fa_core::OtpKind::Hotp { .. })
                ) {
                    self.persist();
                }
                self.set_notice(format!("Copied {value} to clipboard"));
            }
            Err(err) => self.error = Some(err.to_string()),
        }
    }

    fn delete_account(&mut self, id: &str) {
        if let Some(vault) = self.vault.as_mut() {
            match vault.remove(id) {
                Ok(account) => {
                    self.persist();
                    self.confirm_delete = None;
                    self.set_notice(format!("Removed {}", account.display_name()));
                }
                Err(err) => self.error = Some(err.to_string()),
            }
        }
    }
}

fn ctx_clone(ui: &egui::Ui) -> egui::Context {
    ui.ctx().clone()
}

// Keep `build_uri` reachable when callers want to display provisioning URIs directly.
#[allow(dead_code)]
fn _uri_helper(
    issuer: &str,
    label: &str,
    config: &easy2fa_core::OtpConfig,
) -> easy2fa_core::Result<String> {
    build_uri(issuer, label, config)
}
