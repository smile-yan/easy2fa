//! Shared egui UI for desktop, Android and iOS.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use easy2fa_core::{Vault, build_uri, now};
use eframe::egui::{self, Color32, RichText, TextEdit};

const AUTO_LOCK: Duration = Duration::from_secs(5 * 60);

pub struct Easy2FaApp {
    vault_path: PathBuf,
    vault: Option<Vault>,
    /// Kept in memory only while unlocked; cleared on lock.
    password: String,
    password_input: String,
    error: Option<String>,
    notice: Option<String>,
    search: String,
    show_add: bool,
    uri_input: String,
    show_backup: bool,
    backup_text: String,
    confirm_delete: Option<String>,
    last_activity: Instant,
}

impl Easy2FaApp {
    pub fn new(vault_path: PathBuf) -> Self {
        Self {
            vault_path,
            vault: None,
            password: String::new(),
            password_input: String::new(),
            error: None,
            notice: None,
            search: String::new(),
            show_add: false,
            uri_input: String::new(),
            show_backup: false,
            backup_text: String::new(),
            confirm_delete: None,
            last_activity: Instant::now(),
        }
    }

    fn touch(&mut self) {
        self.last_activity = Instant::now();
    }

    fn lock(&mut self) {
        self.vault = None;
        self.password.clear();
        self.password_input.clear();
        self.show_add = false;
        self.show_backup = false;
        self.backup_text.clear();
        self.confirm_delete = None;
        self.notice = Some("Vault locked".into());
        self.error = None;
    }

    fn unlock_or_create(&mut self) {
        self.error = None;
        self.notice = None;
        let password = self.password_input.clone();
        let exists = self.vault_path.is_file();
        if !exists && password.len() < 8 {
            self.error = Some("Use at least 8 characters for a new vault password".into());
            return;
        }
        let result = if exists {
            Vault::open(&self.vault_path, &password)
        } else {
            Vault::create(&self.vault_path, &password)
        };
        match result {
            Ok(vault) => {
                self.vault = Some(vault);
                self.password = password;
                self.password_input.clear();
                self.touch();
            }
            Err(err) => {
                self.error = Some(err.to_string());
                self.password_input.clear();
            }
        }
    }

    fn persist(&mut self) {
        if let Some(vault) = &self.vault
            && let Err(err) = vault.save(&self.password)
        {
            self.error = Some(format!("Failed to save vault: {err}"));
        }
    }

    fn set_notice(&mut self, message: impl Into<String>) {
        self.notice = Some(message.into());
        self.error = None;
        self.touch();
    }
}

impl eframe::App for Easy2FaApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Repaint at least twice per second so countdowns stay accurate.
        ctx.request_repaint_after(Duration::from_millis(500));

        if self.vault.is_some() && self.last_activity.elapsed() > AUTO_LOCK {
            self.lock();
        }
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
                self.draw_lock_screen(ui);
            } else {
                self.draw_main(ui, narrow);
            }
        });
    }
}

impl Easy2FaApp {
    fn draw_lock_screen(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            ui.label(RichText::new("easy2fa").size(32.0).strong());
            ui.label("Cross-platform two-factor authenticator");
            ui.add_space(24.0);
        });

        let width = ui.available_width().min(340.0);
        ui.vertical_centered(|ui| {
            ui.set_width(width);
            let creating = !self.vault_path.is_file();
            ui.label(if creating {
                "Create a new encrypted vault"
            } else {
                "Unlock your encrypted vault"
            });
            ui.add_space(8.0);
            let response = ui.add(
                TextEdit::singleline(&mut self.password_input)
                    .password(true)
                    .hint_text("Master password")
                    .desired_width(width)
                    .interactive(true),
            );
            ui.add_space(12.0);
            if ui
                .add_sized(
                    [width, 40.0],
                    egui::Button::new(if creating { "Create vault" } else { "Unlock" }),
                )
                .clicked()
                || (response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                self.unlock_or_create();
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("Vault: {}", self.vault_path.display()))
                    .small()
                    .weak(),
            );

            if let Some(error) = &self.error {
                ui.add_space(12.0);
                ui.colored_label(Color32::RED, error);
            }
            if let Some(notice) = &self.notice {
                ui.add_space(12.0);
                ui.label(RichText::new(notice).color(Color32::GRAY));
            }
        });
    }

    fn draw_main(&mut self, ui: &mut egui::Ui, narrow: bool) {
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
                                    self.touch();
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
                                                self.touch();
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
                if ui.button("Add").clicked() {
                    self.show_add = !self.show_add;
                    self.touch();
                }
                if ui.button("Lock").clicked() {
                    self.lock();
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
                    if ui.button("Lock").clicked() {
                        self.lock();
                    }
                    if ui.button("Backup").clicked() {
                        self.show_backup = !self.show_backup;
                        self.touch();
                    }
                    if ui.button("＋ Add account").clicked() {
                        self.show_add = !self.show_add;
                        self.touch();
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
                    self.touch();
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
                    self.touch();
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
                    self.touch();
                }
            });
        });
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
