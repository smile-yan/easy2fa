//! Shared egui UI for desktop, Android and iOS.

use std::path::PathBuf;
use std::time::Duration;

use easy2fa_core::{Vault, build_uri, now};
use easy2fa_scan::{ScanStatus, Scanner};
use eframe::egui::{self, Color32, RichText, TextEdit, Widget};

/// Design tokens shared with the desktop (Tauri) UI in `ui/styles.css`.
///
/// The desktop app ships light and dark themes; the mobile egui UI follows
/// the desktop dark palette so all platforms look consistent.
mod theme {
    use eframe::egui::Color32;

    pub const BG: Color32 = Color32::from_rgb(0x0a, 0x0f, 0x16);
    pub const SURFACE: Color32 = Color32::from_rgb(0x11, 0x19, 0x23);
    pub const SURFACE_2: Color32 = Color32::from_rgb(0x0d, 0x14, 0x1d);
    pub const SURFACE_3: Color32 = Color32::from_rgb(0x18, 0x22, 0x2f);
    pub const SURFACE_HOVER: Color32 = Color32::from_rgb(0x1f, 0x2b, 0x3b);
    pub const TEXT: Color32 = Color32::from_rgb(0xe8, 0xee, 0xf7);
    pub const TEXT_2: Color32 = Color32::from_rgb(0xa3, 0xb1, 0xc4);
    pub const MUTED: Color32 = Color32::from_rgb(0x6e, 0x7e, 0x93);
    pub const ACCENT: Color32 = Color32::from_rgb(0x34, 0xd3, 0x99);
    pub const ACCENT_STRONG: Color32 = Color32::from_rgb(0x6e, 0xe7, 0xb7);
    pub const ACCENT_CONTRAST: Color32 = Color32::from_rgb(0x04, 0x24, 0x1a);
    /// Accent at 12% opacity over the dark background (chips, selection).
    pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0x14, 0x33, 0x2b);
    pub const DANGER: Color32 = Color32::from_rgb(0xf8, 0x71, 0x71);
    pub const WARN: Color32 = Color32::from_rgb(0xfb, 0xbf, 0x24);
    pub const CODE: Color32 = Color32::from_rgb(0xf1, 0xf5, 0xf9);

    /// `--border`: white at 7% opacity.
    pub fn border() -> Color32 {
        Color32::from_white_alpha(18)
    }

    /// `--border-strong`: white at 15% opacity.
    pub fn border_strong() -> Color32 {
        Color32::from_white_alpha(38)
    }

    /// `--danger-soft`: danger at low opacity (error banners, chips).
    pub fn danger_soft() -> Color32 {
        Color32::from_rgba_unmultiplied(0xf8, 0x71, 0x71, 30)
    }

    /// `--warn-soft`: warning at low opacity.
    pub fn warn_soft() -> Color32 {
        Color32::from_rgba_unmultiplied(0xfb, 0xbf, 0x24, 26)
    }

    /// egui [`Visuals`](eframe::egui::Visuals) built from the tokens above.
    pub fn visuals() -> eframe::egui::Visuals {
        use eframe::egui::{Stroke, Visuals, style::WidgetVisuals};

        let widget = |bg_fill, weak_bg_fill, bg_stroke, fg_color| WidgetVisuals {
            bg_fill,
            weak_bg_fill,
            bg_stroke,
            corner_radius: 10.into(),
            fg_stroke: Stroke::new(1.0, fg_color),
            expansion: 0.0,
        };

        let mut visuals = Visuals::dark();
        visuals.dark_mode = true;
        // Keep "weak" captions (`.weak()`) at the desktop muted tone.
        visuals.weak_text_alpha = 0.62;
        visuals.weak_text_color = Some(MUTED);
        visuals.hyperlink_color = ACCENT;
        // Panels and windows sit directly on the app background.
        visuals.panel_fill = BG;
        visuals.window_fill = BG;
        visuals.window_stroke = Stroke::new(1.0, border());
        visuals.window_corner_radius = 18.into();
        // Cards / groups / separators.
        visuals.faint_bg_color = SURFACE;
        // Text edits and scroll bars.
        visuals.extreme_bg_color = SURFACE_2;
        visuals.text_edit_bg_color = Some(SURFACE_2);
        visuals.selection.bg_fill = ACCENT_SOFT;
        visuals.selection.stroke = Stroke::new(1.0, ACCENT);
        visuals.warn_fg_color = WARN;
        visuals.error_fg_color = DANGER;
        visuals.widgets.noninteractive =
            widget(SURFACE, SURFACE_2, Stroke::new(1.0, border()), TEXT);
        visuals.widgets.inactive = widget(SURFACE_3, SURFACE_3, Stroke::new(1.0, border()), TEXT);
        visuals.widgets.hovered = widget(
            SURFACE_HOVER,
            SURFACE_HOVER,
            Stroke::new(1.0, border_strong()),
            TEXT,
        );
        visuals.widgets.active = widget(ACCENT, ACCENT, Stroke::new(1.0, ACCENT), ACCENT_CONTRAST);
        visuals.widgets.open = widget(
            SURFACE_HOVER,
            SURFACE_HOVER,
            Stroke::new(1.0, border_strong()),
            TEXT,
        );
        visuals
    }
}

/// A filled accent button matching the desktop `.btn-primary`.
fn primary_button(text: &'static str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).color(theme::ACCENT_CONTRAST))
        .fill(theme::ACCENT)
        .stroke(egui::Stroke::NONE)
}

/// A surface card matching the desktop `.card` (radius 18, 1px border).
fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::SURFACE)
        .stroke(egui::Stroke::new(1.0, theme::border()))
        .corner_radius(18)
        .inner_margin(egui::Margin::symmetric(16, 14))
}

/// A soft danger button (`.btn-danger` on the desktop).
fn danger_soft_button(text: &'static str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).color(theme::DANGER))
        .fill(theme::danger_soft())
        .stroke(egui::Stroke::NONE)
}

/// A soft rounded banner for notices and errors.
fn banner(ui: &mut egui::Ui, text: String, fg: Color32, bg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).small());
        });
}

/// Per-kind account badge, mirroring the desktop `.badge-*` chips.
fn kind_badge(ui: &mut egui::Ui, kind: &str) {
    let (fg, bg) = match kind {
        "TOTP" => (theme::ACCENT, theme::ACCENT_SOFT),
        "HOTP" => (
            Color32::from_rgb(0xa5, 0xb4, 0xfc),
            Color32::from_rgba_unmultiplied(99, 102, 241, 30),
        ),
        _ => (
            Color32::from_rgb(0x67, 0xe8, 0xf9),
            Color32::from_rgba_unmultiplied(34, 211, 238, 26),
        ),
    };
    egui::Frame::new()
        .fill(bg)
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(kind).color(fg).small());
        });
}

/// Circular countdown timer like the desktop `.timer` ring.
fn countdown_ring(ui: &mut egui::Ui, fraction: f32, seconds: u64) {
    use std::f32::consts::{FRAC_PI_2, TAU};

    let size = 44.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = size / 2.0 - 3.5;
    painter.circle(
        center,
        radius,
        Color32::TRANSPARENT,
        egui::Stroke::new(3.0, theme::SURFACE_3),
    );
    let frac = fraction.clamp(0.0, 1.0);
    if frac > 0.0 {
        let segments = 48;
        let mut prev = center + egui::vec2(0.0, -radius);
        for i in 1..=segments {
            let angle = -FRAC_PI_2 + TAU * frac * (i as f32) / (segments as f32);
            let next = center + egui::vec2(angle.cos(), angle.sin()) * radius;
            painter.line_segment([prev, next], egui::Stroke::new(3.0, theme::ACCENT));
            prev = next;
        }
    }
    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        format!("{seconds}s"),
        egui::FontId::proportional(12.0),
        theme::ACCENT,
    );
}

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
        // Keep the mobile UI on the same design tokens as the desktop app.
        ctx.set_visuals(theme::visuals());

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

        #[cfg(target_os = "android")]
        {
            // egui-winit only applies safe-area insets on iOS; on Android the
            // app renders under the status bar, so leave room for it.
            ui.add_space(28.0);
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
            ui.label(RichText::new("AUTHENTICATOR").small().weak());
            ui.add_space(24.0);
            ui.label("Could not open vault");
            if let Some(error) = &self.error {
                ui.add_space(8.0);
                ui.colored_label(theme::DANGER, error);
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!("Vault: {}", self.vault_path.display()))
                    .small()
                    .weak(),
            );
            ui.add_space(12.0);
            if primary_button("Retry").ui(ui).clicked() {
                self.load_vault();
            }
        });
    }

    fn draw_main(&mut self, ui: &mut egui::Ui, narrow: bool) {
        if self.scan.is_some() {
            self.draw_scan_view(ui);
            return;
        }

        ui.spacing_mut().item_spacing = egui::vec2(8.0, 10.0);
        self.draw_toolbar(ui, narrow);

        if let Some(error) = self.error.clone() {
            banner(ui, error, theme::DANGER, theme::danger_soft());
        }
        if let Some(notice) = self.notice.clone() {
            banner(ui, notice, theme::ACCENT, theme::ACCENT_SOFT);
        }

        if self.show_add {
            self.draw_add_dialog(ui, narrow);
        }
        if self.show_backup {
            self.draw_backup_dialog(ui, narrow);
        }

        ui.add_space(2.0);
        ui.separator();
        ui.add_space(6.0);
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
            self.draw_empty_state(ui, accounts.is_empty());
            return;
        }

        egui::ScrollArea::vertical()
            // Fill the screen width instead of shrinking to the widest card.
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                for account in visible {
                    let id = account.id.clone();
                    let code = account.otp.code(timestamp).ok();
                    let confirm = self.confirm_delete.as_deref() == Some(id.as_str());

                    card_frame().show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        if narrow {
                            self.draw_card_narrow(ui, &account, &code, &id, confirm);
                        } else {
                            self.draw_card_wide(ui, &account, &code, &id, confirm);
                        }
                    });
                }
                // Keep the last card clear of the Android navigation bar.
                ui.add_space(32.0);
            });
    }

    /// Phone layout: vertical card with a full-width copy action.
    fn draw_card_narrow(
        &mut self,
        ui: &mut egui::Ui,
        account: &easy2fa_core::Account,
        code: &Option<easy2fa_core::OtpCode>,
        id: &str,
        confirm: bool,
    ) {
        ui.horizontal(|ui| {
            let title = if account.issuer.is_empty() {
                &account.label
            } else {
                &account.issuer
            };
            ui.label(RichText::new(title).size(17.0).strong().color(theme::TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                kind_badge(ui, account.kind_name());
            });
        });

        let meta = match (account.issuer.is_empty(), account.label.is_empty()) {
            (false, false) => format!(
                "{}  ·  {} · {} digits",
                account.label,
                account.otp.algorithm.as_str(),
                account.otp.digits
            ),
            _ => format!(
                "{} · {} digits",
                account.otp.algorithm.as_str(),
                account.otp.digits
            ),
        };
        ui.label(RichText::new(meta).small().color(theme::TEXT_2));

        ui.add_space(4.0);
        match code {
            Some(code) => {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&code.value)
                            .size(34.0)
                            .monospace()
                            .strong()
                            .color(theme::CODE),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(remaining) = code.remaining {
                            let period = account.otp.kind.period().unwrap_or(30);
                            countdown_ring(ui, remaining as f32 / period as f32, remaining);
                        }
                    });
                });
            }
            None => {
                ui.label(RichText::new("Code unavailable").small().weak());
            }
        }

        ui.add_space(4.0);
        if !confirm {
            ui.horizontal(|ui| {
                let gap = 8.0;
                let delete_w = 44.0;
                let copy_w = (ui.available_width() - gap - delete_w).max(0.0);
                if ui
                    .add_sized([copy_w, 42.0], primary_button("Copy code"))
                    .clicked()
                {
                    self.copy_code(id, ctx_clone(ui));
                }
                if ui
                    .add_sized([delete_w, 42.0], danger_soft_button("×"))
                    .clicked()
                {
                    self.confirm_delete = Some(id.to_string());
                }
            });
        } else {
            ui.label(
                RichText::new("Remove this account?")
                    .small()
                    .color(theme::DANGER),
            );
            ui.horizontal(|ui| {
                let gap = 8.0;
                let w = ((ui.available_width() - gap) / 2.0).max(0.0);
                if ui
                    .add_sized([w, 40.0], egui::Button::new("Cancel"))
                    .clicked()
                {
                    self.confirm_delete = None;
                }
                if ui
                    .add_sized([w, 40.0], danger_soft_button("Delete"))
                    .clicked()
                {
                    self.delete_account(id);
                }
            });
        }
    }

    /// Wide layout (tablets / desktop window): single-row card.
    fn draw_card_wide(
        &mut self,
        ui: &mut egui::Ui,
        account: &easy2fa_core::Account,
        code: &Option<easy2fa_core::OtpCode>,
        id: &str,
        confirm: bool,
    ) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_min_width(200.0);
                let title = if account.issuer.is_empty() {
                    &account.label
                } else {
                    &account.issuer
                };
                ui.label(RichText::new(title).strong().color(theme::TEXT));
                if !account.issuer.is_empty() && !account.label.is_empty() {
                    ui.label(RichText::new(&account.label).color(theme::TEXT_2));
                }
                ui.label(
                    RichText::new(format!(
                        "{} · {} digits",
                        account.otp.algorithm.as_str(),
                        account.otp.digits
                    ))
                    .small()
                    .color(theme::TEXT_2),
                );
            });
            kind_badge(ui, account.kind_name());
            match code {
                Some(code) => {
                    ui.label(
                        RichText::new(&code.value)
                            .size(30.0)
                            .monospace()
                            .strong()
                            .color(theme::CODE),
                    );
                    if let Some(remaining) = code.remaining {
                        let period = account.otp.kind.period().unwrap_or(30);
                        countdown_ring(ui, remaining as f32 / period as f32, remaining);
                    }
                }
                None => {
                    ui.label(RichText::new("—").small().weak());
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if confirm {
                    if ui
                        .add_sized([72.0, 34.0], danger_soft_button("Delete"))
                        .clicked()
                    {
                        self.delete_account(id);
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm_delete = None;
                    }
                } else {
                    if ui.add_sized([70.0, 34.0], primary_button("Copy")).clicked() {
                        self.copy_code(id, ctx_clone(ui));
                    }
                    if ui.button(RichText::new("×").color(theme::DANGER)).clicked() {
                        self.confirm_delete = Some(id.to_string());
                    }
                }
            });
        });
    }

    fn draw_empty_state(&mut self, ui: &mut egui::Ui, vault_empty: bool) {
        ui.add_space(64.0);
        ui.vertical_centered(|ui| {
            if vault_empty {
                ui.label(
                    RichText::new("No accounts yet")
                        .size(20.0)
                        .strong()
                        .color(theme::TEXT),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Add an account to start generating codes.")
                        .small()
                        .weak(),
                );
                ui.add_space(20.0);
                let w = ui.available_width().min(320.0);
                if ui
                    .add_sized([w, 44.0], primary_button("+ Add your first account"))
                    .clicked()
                {
                    self.show_add = true;
                }
            } else {
                ui.label(
                    RichText::new("No matching accounts")
                        .size(18.0)
                        .strong()
                        .color(theme::TEXT),
                );
                ui.add_space(6.0);
                ui.label(RichText::new("Try a different search.").small().weak());
            }
        });
    }

    fn draw_toolbar(&mut self, ui: &mut egui::Ui, narrow: bool) {
        if narrow {
            // Row 1: brand + backup.
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("easy2fa")
                        .size(22.0)
                        .strong()
                        .color(theme::TEXT),
                );
                ui.label(
                    RichText::new("AUTHENTICATOR")
                        .size(11.0)
                        .color(theme::MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(RichText::new("Backup").small()))
                        .clicked()
                    {
                        self.show_backup = !self.show_backup;
                    }
                });
            });
            // Row 2: full-width search.
            let search_w = ui.available_width();
            ui.add_sized(
                [search_w, 38.0],
                TextEdit::singleline(&mut self.search).hint_text("Search accounts"),
            );
            // Row 3: primary add + scan.
            ui.horizontal(|ui| {
                let gap = 10.0;
                let total = ui.available_width();
                let scan_w = (total * 0.38).clamp(120.0, 220.0);
                let add_w = (total - scan_w - gap).max(0.0);
                if ui
                    .add_sized([add_w, 44.0], primary_button("+ Add account"))
                    .clicked()
                {
                    self.show_add = !self.show_add;
                }
                if ui
                    .add_sized(
                        [scan_w, 44.0],
                        egui::Button::new(RichText::new("Scan QR").small()),
                    )
                    .clicked()
                {
                    self.start_scan();
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("easy2fa")
                        .size(20.0)
                        .strong()
                        .color(theme::TEXT),
                );
                ui.label(RichText::new("AUTHENTICATOR").small().weak());
                ui.add_space(12.0);
                let search_w = (ui.available_width() * 0.4).clamp(160.0, 360.0);
                ui.add_sized(
                    [search_w, 32.0],
                    TextEdit::singleline(&mut self.search).hint_text("Search accounts"),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Backup").clicked() {
                        self.show_backup = !self.show_backup;
                    }
                    if primary_button("+ Add account").ui(ui).clicked() {
                        self.show_add = !self.show_add;
                    }
                    if ui.button("Scan QR").clicked() {
                        self.start_scan();
                    }
                });
            });
        }
    }

    fn draw_add_dialog(&mut self, ui: &mut egui::Ui, narrow: bool) {
        card_frame().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(
                RichText::new("Add account")
                    .size(17.0)
                    .strong()
                    .color(theme::TEXT),
            );
            ui.label(
                RichText::new("Paste an otpauth:// or steam:// URI")
                    .small()
                    .weak(),
            );
            // Multiline edits grow to fill all available height, so pin the
            // input to a small fixed-height box to keep the dialog compact.
            let input_w = if narrow { ui.available_width() } else { 460.0 };
            let response = ui
                .allocate_ui(egui::vec2(input_w, 76.0), |ui| {
                    ui.add(
                        TextEdit::multiline(&mut self.uri_input)
                            .hint_text(
                                "otpauth://totp/GitHub:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub",
                            )
                            .desired_width(input_w),
                    )
                })
                .inner;
            ui.add_space(2.0);
            // `with_layout` scopes take all remaining vertical space, so pin
            // the button row to a fixed height to keep the dialog compact.
            let row_w = ui.available_width();
            ui.allocate_ui(egui::vec2(row_w, 38.0), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut add_clicked =
                        ui.add_sized([96.0, 38.0], primary_button("Add")).clicked();
                    if ui.add(egui::Button::new("Cancel")).clicked() {
                        self.show_add = false;
                        self.uri_input.clear();
                    }
                    if !add_clicked {
                        add_clicked =
                            response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    }
                    if add_clicked {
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
                });
            });
        });
    }

    fn draw_backup_dialog(&mut self, ui: &mut egui::Ui, narrow: bool) {
        card_frame().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(
                RichText::new("Backup & restore")
                    .size(17.0)
                    .strong()
                    .color(theme::TEXT),
            );
            ui.label(
                RichText::new(
                    "These otpauth:// URIs contain unencrypted secrets — keep them safe.",
                )
                .small()
                .weak(),
            );
            if self.backup_text.is_empty()
                && let Some(vault) = &self.vault
                && let Ok(uris) = vault.export_uris()
            {
                self.backup_text = uris.join("\n");
            }
            let backup_w = if narrow { ui.available_width() } else { 500.0 };
            ui.allocate_ui(egui::vec2(backup_w, 108.0), |ui| {
                ui.add(TextEdit::multiline(&mut self.backup_text).desired_width(backup_w));
            });
            ui.add_space(2.0);
            let row_w = ui.available_width();
            ui.allocate_ui(egui::vec2(row_w, 38.0), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let import_clicked = ui
                        .add_sized([150.0, 38.0], primary_button("Import pasted URIs"))
                        .clicked();
                    if ui.add(egui::Button::new("Copy all")).clicked() {
                        ui.ctx().copy_text(self.backup_text.clone());
                        self.set_notice("Backup URIs copied to clipboard");
                    }
                    if ui.add(egui::Button::new("Close")).clicked() {
                        self.show_backup = false;
                        self.backup_text.clear();
                    }
                    if import_clicked {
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
                });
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
                let corner_stroke = egui::Stroke::new(3.0, theme::ACCENT);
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
                    egui::Stroke::new(2.0, theme::ACCENT_STRONG),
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
                        primary_button("Allow camera access"),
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
                ui.colored_label(theme::DANGER, message);
                if ui
                    .add_sized([120.0, 36.0], primary_button("Try again"))
                    .clicked()
                {
                    retry_clicked = true;
                }
            }
        }
        if let Some(error) = &scan_error {
            ui.add_space(6.0);
            banner(ui, error.clone(), theme::WARN, theme::warn_soft());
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
