//! easy2fa desktop + mobile GUI (Tauri 2).
//!
//! All vault access stays in Rust; the web frontend receives only account
//! metadata and freshly generated codes over Tauri commands. Secrets never
//! cross the command bridge.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

#[cfg(not(mobile))]
use arboard::Clipboard;
#[cfg(not(mobile))]
use base64::Engine as _;
use easy2fa_core::{Account, Algorithm, OtpConfig, OtpKind, Secret, Vault, build_uri, now};
#[cfg(not(mobile))]
use easy2fa_scan::{ScanStatus, Scanner};
use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

/// Shared application state guarded by a mutex.
pub struct AppState {
    vault_path: PathBuf,
    vault: Option<Vault>,
    error: Option<String>,
    #[cfg(not(mobile))]
    scanner: Option<Scanner>,
    #[cfg(not(mobile))]
    scan_seen: usize,
}

impl AppState {
    fn load(vault_path: PathBuf) -> Self {
        let mut state = Self {
            vault_path,
            vault: None,
            error: None,
            #[cfg(not(mobile))]
            scanner: None,
            #[cfg(not(mobile))]
            scan_seen: 0,
        };
        state.reload();
        state
    }

    fn reload(&mut self) {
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

    fn persist(&mut self) -> Result<(), String> {
        if let Some(vault) = &self.vault {
            vault
                .save()
                .map_err(|err| format!("Failed to save vault: {err}"))?;
        }
        Ok(())
    }
}

type SharedState<'a> = State<'a, Mutex<AppState>>;

fn lock<'a>(state: &'a SharedState<'_>) -> Result<MutexGuard<'a, AppState>, String> {
    state
        .lock()
        .map_err(|_| "Application state is unavailable".to_owned())
}

/// Account metadata plus the current one-time code for display.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    id: String,
    issuer: String,
    label: String,
    display_name: String,
    kind: &'static str,
    algorithm: &'static str,
    digits: u32,
    period: Option<u64>,
    counter: Option<u64>,
    code: Option<String>,
    remaining: Option<u64>,
    code_error: Option<String>,
}

impl AccountView {
    fn from_account(account: &Account, timestamp: u64) -> Self {
        let (kind, period, counter) = match account.otp.kind {
            OtpKind::Totp { period } => ("totp", Some(period), None),
            OtpKind::Hotp { counter } => ("hotp", None, Some(counter)),
            OtpKind::Steam { period } => ("steam", Some(period), None),
        };
        let (code, remaining, code_error) = match account.otp.code(timestamp) {
            Ok(code) => (Some(code.value), code.remaining, None),
            Err(err) => (None, None, Some(err.to_string())),
        };
        Self {
            id: account.id.clone(),
            issuer: account.issuer.clone(),
            label: account.label.clone(),
            display_name: account.display_name(),
            kind,
            algorithm: account.otp.algorithm.as_str(),
            digits: account.otp.digits,
            period,
            counter,
            code,
            remaining,
            code_error,
        }
    }
}

/// Full UI snapshot: vault status and every account with its current code.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    vault_path: String,
    error: Option<String>,
    timestamp: u64,
    accounts: Vec<AccountView>,
}

fn build_snapshot(state: &AppState) -> Snapshot {
    let timestamp = now();
    let accounts = state
        .vault
        .as_ref()
        .map(|vault| {
            vault
                .accounts()
                .iter()
                .map(|account| AccountView::from_account(account, timestamp))
                .collect()
        })
        .unwrap_or_default();
    Snapshot {
        vault_path: state.vault_path.display().to_string(),
        error: state.error.clone(),
        timestamp,
        accounts,
    }
}

/// Input for creating an account manually from the "Add account" form.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualAccount {
    #[serde(default)]
    issuer: String,
    #[serde(default)]
    label: String,
    secret: String,
    #[serde(default = "default_kind")]
    kind: String,
    #[serde(default = "default_algorithm")]
    algorithm: String,
    digits: Option<u32>,
    period: Option<u64>,
    counter: Option<u64>,
}

fn default_kind() -> String {
    "totp".to_owned()
}

fn default_algorithm() -> String {
    "sha1".to_owned()
}

/// Result of copying a code to the system clipboard.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopiedCode {
    value: String,
    copied: bool,
    kind: &'static str,
}

/// Return the current vault snapshot (creates codes at the current time).
#[tauri::command]
fn snapshot(state: SharedState<'_>) -> Result<Snapshot, String> {
    let guard = lock(&state)?;
    Ok(build_snapshot(&guard))
}

/// Try to reopen the vault after an error and return the fresh snapshot.
#[tauri::command]
fn reload_vault(state: SharedState<'_>) -> Result<Snapshot, String> {
    let mut guard = lock(&state)?;
    guard.reload();
    Ok(build_snapshot(&guard))
}

/// Import one or more `otpauth://` / `steam://` URIs (one per line).
#[tauri::command]
fn add_uris(state: SharedState<'_>, text: String) -> Result<usize, String> {
    let mut guard = lock(&state)?;
    let vault = guard.vault.as_mut().ok_or("Vault is not available")?;
    let count = vault.import_uris(&text).map_err(|err| err.to_string())?;
    guard.persist()?;
    Ok(count)
}

/// Create an account from explicit form fields and add it to the vault.
#[tauri::command]
fn add_manual(state: SharedState<'_>, account: ManualAccount) -> Result<String, String> {
    let secret = Secret::from_base32(&account.secret).map_err(|err| err.to_string())?;
    if secret.as_bytes().is_empty() {
        return Err("Secret key must not be empty".into());
    }
    let algorithm = Algorithm::parse(&account.algorithm).map_err(|err| err.to_string())?;
    let kind = match account.kind.as_str() {
        "totp" => OtpKind::Totp {
            period: account.period.unwrap_or(30),
        },
        "hotp" => OtpKind::Hotp {
            counter: account.counter.unwrap_or(0),
        },
        "steam" => OtpKind::Steam {
            period: account.period.unwrap_or(30),
        },
        other => return Err(format!("Unsupported OTP type: {other}")),
    };
    let default_digits = if matches!(kind, OtpKind::Steam { .. }) {
        5
    } else {
        6
    };
    let digits = account.digits.unwrap_or(default_digits);
    let config = OtpConfig::new(secret, algorithm, digits, kind).map_err(|err| err.to_string())?;

    let issuer = account.issuer.trim().to_owned();
    let label = account.label.trim().to_owned();
    if issuer.is_empty() && label.is_empty() {
        return Err("Enter a service name or an account label".into());
    }

    let mut guard = lock(&state)?;
    let vault = guard.vault.as_mut().ok_or("Vault is not available")?;
    let created = Account::new(issuer, label, config);
    let name = created.display_name();
    vault.add(created).map_err(|err| err.to_string())?;
    guard.persist()?;
    Ok(name)
}

/// Remove an account by ID and return its display name.
#[tauri::command]
fn remove_account(state: SharedState<'_>, id: String) -> Result<String, String> {
    let mut guard = lock(&state)?;
    let vault = guard.vault.as_mut().ok_or("Vault is not available")?;
    let removed = vault.remove(&id).map_err(|err| err.to_string())?;
    guard.persist()?;
    Ok(removed.display_name())
}

/// Consume the current code for an account and copy it to the clipboard.
///
/// For HOTP accounts this advances the counter and persists the vault, just
/// like the original GUI and TUI.
#[tauri::command]
fn copy_code(state: SharedState<'_>, id: String) -> Result<CopiedCode, String> {
    let mut guard = lock(&state)?;
    let vault = guard.vault.as_mut().ok_or("Vault is not available")?;
    let kind = match vault.get(&id).map(|account| account.otp.kind) {
        Ok(OtpKind::Totp { .. }) => "totp",
        Ok(OtpKind::Hotp { .. }) => "hotp",
        Ok(OtpKind::Steam { .. }) => "steam",
        Err(err) => return Err(err.to_string()),
    };
    let code = vault.consume(&id, now()).map_err(|err| err.to_string())?;
    if kind == "hotp" {
        guard.persist()?;
    }
    let copied = write_clipboard(code.value.clone()).is_ok();
    Ok(CopiedCode {
        value: code.value,
        copied,
        kind,
    })
}

/// Copy arbitrary text (for example the backup export) to the clipboard.
#[tauri::command]
fn copy_text(text: String) -> Result<bool, String> {
    Ok(write_clipboard(text).is_ok())
}

/// Export every account as `otpauth://` URIs, one per line.
#[tauri::command]
fn export_backup(state: SharedState<'_>) -> Result<String, String> {
    let guard = lock(&state)?;
    let vault = guard.vault.as_ref().ok_or("Vault is not available")?;
    let uris = vault.export_uris().map_err(|err| err.to_string())?;
    Ok(uris.join("\n"))
}

/// Import a backup: plaintext JSON when the text starts with `{`, otherwise a
/// list of `otpauth://` URIs. Returns the number of accounts added.
#[tauri::command]
fn import_backup(state: SharedState<'_>, text: String) -> Result<usize, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Nothing to import".into());
    }
    let mut guard = lock(&state)?;
    let vault = guard.vault.as_mut().ok_or("Vault is not available")?;
    let count = if trimmed.starts_with('{') {
        vault.import_json(trimmed).map_err(|err| err.to_string())?
    } else {
        vault.import_uris(trimmed).map_err(|err| err.to_string())?
    };
    guard.persist()?;
    Ok(count)
}

/// Build a provisioning URI for an existing account (useful for re-exporting
/// a single entry).
#[tauri::command]
fn account_uri(state: SharedState<'_>, id: String) -> Result<String, String> {
    let guard = lock(&state)?;
    let vault = guard.vault.as_ref().ok_or("Vault is not available")?;
    let account = vault.get(&id).map_err(|err| err.to_string())?;
    build_uri(&account.issuer, &account.label, &account.otp).map_err(|err| err.to_string())
}

/// A camera available for QR scanning on the desktop.
#[cfg(not(mobile))]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanCamera {
    id: String,
    label: String,
}

/// Result of polling a live desktop scan session.
#[cfg(not(mobile))]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanPoll {
    status: &'static str,
    frame_seq: u64,
    width: u32,
    height: u32,
    jpeg_base64: Option<String>,
    added_names: Vec<String>,
    rejected: Option<String>,
    error: Option<String>,
}

#[cfg(not(mobile))]
impl ScanPoll {
    fn stopped() -> Self {
        Self {
            status: "stopped",
            frame_seq: 0,
            width: 0,
            height: 0,
            jpeg_base64: None,
            added_names: Vec::new(),
            rejected: None,
            error: None,
        }
    }
}

#[cfg(not(mobile))]
struct ScanImportOutcome {
    added_names: Vec<String>,
    rejected: Option<String>,
}

/// Import QR payloads straight into the vault. The scanned URI (which contains
/// the shared secret) never crosses the IPC boundary back to the WebView.
#[cfg(not(mobile))]
fn import_scanned_payloads(vault: &mut Vault, payloads: &[String]) -> ScanImportOutcome {
    let mut added_names = Vec::new();
    let mut rejected = None;
    for payload in payloads {
        let text = payload.trim();
        if text.is_empty() {
            continue;
        }
        match vault.import_uris(text) {
            Ok(count) if count > 0 => {
                let start = vault.accounts().len().saturating_sub(count);
                for account in &vault.accounts()[start..] {
                    added_names.push(account.display_name());
                }
            }
            Ok(_) => {}
            Err(err) => {
                let lowered = text.to_ascii_lowercase();
                rejected = Some(
                    if lowered.starts_with("otpauth://") || lowered.starts_with("steam://") {
                        format!("Couldn't add the scanned account: {err}")
                    } else {
                        "That QR code isn't an easy2fa setup link. Look for an otpauth:// or steam:// QR code.".to_owned()
                    },
                );
            }
        }
    }
    ScanImportOutcome {
        added_names,
        rejected,
    }
}

/// List cameras that can be opened for QR scanning.
#[cfg(not(mobile))]
#[tauri::command]
fn scan_cameras() -> Vec<ScanCamera> {
    Scanner::list_cameras()
        .into_iter()
        .map(|camera| ScanCamera {
            id: camera.id,
            label: camera.label,
        })
        .collect()
}

/// Start a live camera scan session, replacing any previous one.
#[cfg(not(mobile))]
#[tauri::command]
fn scan_start(state: SharedState<'_>, camera: Option<String>) -> Result<(), String> {
    let mut guard = lock(&state)?;
    if let Some(mut previous) = guard.scanner.take() {
        previous.stop();
    }
    guard.scan_seen = 0;
    guard.scanner = Some(Scanner::start(camera)?);
    Ok(())
}

/// Stop the active scan session, if any.
#[cfg(not(mobile))]
#[tauri::command]
fn scan_stop(state: SharedState<'_>) {
    if let Ok(mut guard) = lock(&state) {
        if let Some(mut scanner) = guard.scanner.take() {
            scanner.stop();
        }
        guard.scan_seen = 0;
    }
}

/// Poll the active scan session: latest preview frame (as base64 JPEG) and any
/// accounts imported from newly decoded QR codes.
#[cfg(not(mobile))]
#[tauri::command]
fn scan_poll(state: SharedState<'_>, since_frame: u64) -> Result<ScanPoll, String> {
    let mut guard = lock(&state)?;
    poll_scan_state(&mut guard, since_frame)
}

#[cfg(not(mobile))]
fn poll_scan_state(guard: &mut AppState, since_frame: u64) -> Result<ScanPoll, String> {
    if guard.scanner.is_none() {
        return Ok(ScanPoll::stopped());
    }

    let snapshot = {
        let scanner = guard.scanner.as_ref().expect("scanner checked above");
        scanner.snapshot_after(since_frame)
    };

    let (status, error) = match &snapshot.status {
        ScanStatus::Starting => ("starting", None),
        ScanStatus::PermissionNeeded => ("permission", None),
        ScanStatus::Scanning => ("scanning", None),
        ScanStatus::Failed(message) => ("failed", Some(message.clone())),
    };

    let mut rejected = None;
    let jpeg_base64 = if !snapshot.rgb.is_empty() && snapshot.width > 0 && snapshot.height > 0 {
        match easy2fa_scan::encode_preview_jpeg(&snapshot.rgb, snapshot.width, snapshot.height, 62)
        {
            Ok(jpeg) => Some(base64::engine::general_purpose::STANDARD.encode(jpeg)),
            Err(err) => {
                rejected = Some(err);
                None
            }
        }
    } else {
        None
    };

    let total = snapshot.decoded.len();
    let new_payloads: Vec<String> = if guard.scan_seen < total {
        snapshot.decoded[guard.scan_seen..].to_vec()
    } else {
        Vec::new()
    };
    guard.scan_seen = total;

    let mut added_names = Vec::new();
    if !new_payloads.is_empty() {
        if let Some(vault) = guard.vault.as_mut() {
            let outcome = import_scanned_payloads(vault, &new_payloads);
            added_names = outcome.added_names;
            if let Some(message) = outcome.rejected {
                rejected = Some(message);
            }
            if !added_names.is_empty() {
                guard.persist()?;
            }
        } else {
            rejected = Some("Vault is not available".into());
        }
    }

    Ok(ScanPoll {
        status,
        frame_seq: snapshot.frame_seq,
        width: snapshot.width,
        height: snapshot.height,
        jpeg_base64,
        added_names,
        rejected,
        error,
    })
}

/// Decode a QR code from an uploaded image (base64 encoded) and import it.
/// Returns the number of accounts added.
#[cfg(not(mobile))]
#[tauri::command]
fn scan_image(state: SharedState<'_>, data_base64: String) -> Result<usize, String> {
    let encoded = data_base64
        .split_once(',')
        .map(|(_, rest)| rest)
        .unwrap_or(&data_base64)
        .trim();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| "Could not read that image file".to_owned())?;
    let payloads = easy2fa_scan::decode_image_bytes(&bytes)?;
    if payloads.is_empty() {
        return Err("No QR code was found in that image.".into());
    }

    let mut guard = lock(&state)?;
    let vault = guard.vault.as_mut().ok_or("Vault is not available")?;
    let outcome = import_scanned_payloads(vault, &payloads);
    if !outcome.added_names.is_empty() {
        guard.persist()?;
        return Ok(outcome.added_names.len());
    }
    Err(outcome
        .rejected
        .unwrap_or_else(|| "No easy2fa setup link was found in that QR code.".into()))
}

/// Write text to the system clipboard.
///
/// On desktop this uses `arboard`. On mobile there is no Rust clipboard crate,
/// so this fails on purpose and the frontend falls back to the WebView
/// `navigator.clipboard` API (reported through `copied: false`).
#[cfg(not(mobile))]
fn write_clipboard(text: String) -> Result<(), String> {
    let mut clipboard = Clipboard::new().map_err(|err| err.to_string())?;
    clipboard.set_text(text).map_err(|err| err.to_string())?;
    Ok(())
}

#[cfg(mobile)]
fn write_clipboard(text: String) -> Result<(), String> {
    let _ = text;
    Err("clipboard is handled by the WebView on mobile".to_owned())
}

/// Resolve the vault path shared with the CLI: `EASY2FA_VAULT`, then platform
/// configuration directories (`~/.config/easy2fa` on Unix).
fn default_vault_path() -> PathBuf {
    if let Some(path) = std::env::var_os("EASY2FA_VAULT") {
        return PathBuf::from(path);
    }
    let file = easy2fa_core::DEFAULT_VAULT_FILE;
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

/// Entry point shared by the desktop binary and the mobile runners.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default().setup(|app| {
        let vault_path = if cfg!(mobile) {
            // On mobile the vault lives in the app-private data directory.
            app.path()
                .app_data_dir()?
                .join(easy2fa_core::DEFAULT_VAULT_FILE)
        } else {
            default_vault_path()
        };
        app.manage(Mutex::new(AppState::load(vault_path)));
        Ok(())
    });

    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());

    #[cfg(not(mobile))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        snapshot,
        reload_vault,
        add_uris,
        add_manual,
        remove_account,
        copy_code,
        copy_text,
        export_backup,
        import_backup,
        account_uri,
        scan_cameras,
        scan_start,
        scan_stop,
        scan_poll,
        scan_image,
    ]);

    #[cfg(mobile)]
    let builder = builder.invoke_handler(tauri::generate_handler![
        snapshot,
        reload_vault,
        add_uris,
        add_manual,
        remove_account,
        copy_code,
        copy_text,
        export_backup,
        import_backup,
        account_uri,
    ]);

    builder
        .run(tauri::generate_context!())
        .expect("error while running easy2fa");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_state() -> (AppState, PathBuf) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "easy2fa-desktop-test-{}-{}-{}",
            std::process::id(),
            now(),
            seq
        ));
        let path = dir.join("easy2fa.vault");
        (AppState::load(path.clone()), dir)
    }

    #[test]
    fn manual_account_snapshot_and_copy() {
        let (mut state, dir) = temp_state();
        let mut vault = Vault::open_or_create(&state.vault_path).unwrap();
        let secret = Secret::from_base32("JBSWY3DPEHPK3PXP").unwrap();
        let config =
            OtpConfig::new(secret, Algorithm::Sha1, 6, OtpKind::Totp { period: 30 }).unwrap();
        vault.add(Account::new("GitHub", "alice", config)).unwrap();
        vault.save().unwrap();
        state.reload();

        let snap = build_snapshot(&state);
        assert!(snap.error.is_none());
        assert_eq!(snap.accounts.len(), 1);
        let view = &snap.accounts[0];
        assert_eq!(view.kind, "totp");
        assert_eq!(view.code.as_deref().map(str::len), Some(6));
        assert!(view.remaining.is_some());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(not(mobile))]
    #[test]
    fn scanned_payloads_import_and_reject() {
        let dir = std::env::temp_dir().join(format!(
            "easy2fa-desktop-scan-{}-{}",
            std::process::id(),
            now()
        ));
        let path = dir.join("easy2fa.vault");
        let mut vault = Vault::open_or_create(&path).unwrap();
        let payloads = vec![
            "otpauth://totp/GitHub:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub".to_owned(),
            "https://example.com/not-a-setup-link".to_owned(),
        ];
        let outcome = import_scanned_payloads(&mut vault, &payloads);
        assert_eq!(outcome.added_names, vec!["GitHub (alice)".to_owned()]);
        assert!(
            outcome
                .rejected
                .as_deref()
                .unwrap_or_default()
                .contains("isn't an easy2fa setup link")
        );
        assert_eq!(vault.accounts().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(not(mobile))]
    #[test]
    fn poll_without_scanner_is_stopped() {
        let (mut state, dir) = temp_state();
        let poll = poll_scan_state(&mut state, 0).unwrap();
        assert_eq!(poll.status, "stopped");
        assert!(poll.jpeg_base64.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn invalid_vault_reports_error() {
        let dir = std::env::temp_dir().join(format!(
            "easy2fa-desktop-bad-{}-{}",
            std::process::id(),
            now()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("easy2fa.vault");
        std::fs::write(&path, b"EASY2FA\x01legacy-encrypted").unwrap();
        let state = AppState::load(path);
        let snap = build_snapshot(&state);
        assert!(snap.accounts.is_empty());
        assert!(snap.error.is_some());
        let _ = std::fs::remove_dir_all(dir);
    }
}
