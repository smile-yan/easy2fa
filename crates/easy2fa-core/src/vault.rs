//! Encrypted vault storage and account management.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::crypto::{self, KdfParams};
use crate::error::{Error, Result};
use crate::otp::{OtpCode, OtpConfig, OtpKind};
use crate::otpauth::{self, ParsedOtp};

/// Current Unix time in seconds.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn random_id() -> String {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("RNG unavailable");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A single 2FA account inside the vault.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    #[serde(default)]
    pub issuer: String,
    pub label: String,
    #[serde(flatten)]
    pub otp: OtpConfig,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub used_count: u64,
    #[serde(default)]
    pub last_used_at: Option<u64>,
}

impl Account {
    pub fn new(issuer: impl Into<String>, label: impl Into<String>, otp: OtpConfig) -> Self {
        let timestamp = now();
        Self {
            id: random_id(),
            issuer: issuer.into(),
            label: label.into(),
            otp,
            notes: String::new(),
            created_at: timestamp,
            updated_at: timestamp,
            used_count: 0,
            last_used_at: None,
        }
    }

    pub fn from_parsed(parsed: ParsedOtp) -> Self {
        Self::new(
            parsed.issuer.unwrap_or_default(),
            parsed.label,
            parsed.config,
        )
    }

    pub fn display_name(&self) -> String {
        if self.issuer.is_empty() {
            self.label.clone()
        } else if self.label.is_empty() {
            self.issuer.clone()
        } else {
            format!("{} ({})", self.issuer, self.label)
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self.otp.kind {
            OtpKind::Totp { .. } => "TOTP",
            OtpKind::Hotp { .. } => "HOTP",
            OtpKind::Steam { .. } => "Steam",
        }
    }
}

#[derive(Serialize, Deserialize)]
struct VaultData {
    #[serde(default = "default_schema")]
    schema: u32,
    #[serde(default)]
    accounts: Vec<Account>,
}

fn default_schema() -> u32 {
    1
}

/// An unlocked, in-memory vault tied to a file path.
#[derive(Debug)]
pub struct Vault {
    path: PathBuf,
    kdf: KdfParams,
    accounts: Vec<Account>,
}

impl Vault {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            kdf: KdfParams::default(),
            accounts: Vec::new(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn kdf(&self) -> KdfParams {
        self.kdf
    }

    pub fn set_kdf(&mut self, kdf: KdfParams) {
        self.kdf = kdf;
    }

    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    pub fn is_empty(&self) -> bool {
        self.accounts.is_empty()
    }

    pub fn exists(path: impl AsRef<Path>) -> bool {
        path.as_ref().is_file()
    }

    /// Create a new empty encrypted vault on disk.
    pub fn create(path: impl Into<PathBuf>, password: &str) -> Result<Self> {
        let vault = Self::new(path);
        vault.save(password)?;
        Ok(vault)
    }

    /// Open and decrypt an existing vault.
    pub fn open(path: impl Into<PathBuf>, password: &str) -> Result<Self> {
        let path = path.into();
        let bytes = fs::read(&path)?;
        let kdf = crypto::kdf_params(&bytes)?;
        let plaintext = crypto::decrypt(&bytes, password)?;
        let data: VaultData = serde_json::from_slice(&plaintext)?;
        Ok(Self {
            path,
            kdf,
            accounts: data.accounts,
        })
    }

    /// Encrypt and atomically write the vault to disk.
    pub fn save(&self, password: &str) -> Result<()> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let data = VaultData {
            schema: default_schema(),
            accounts: self.accounts.clone(),
        };
        let plaintext = serde_json::to_vec(&data)?;
        let encrypted = crypto::encrypt(&plaintext, password, self.kdf)?;

        let tmp = self.path.with_extension("tmp");
        fs::write(&tmp, &encrypted)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
        }
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    /// Add an account, assigning a fresh ID if needed.
    pub fn add(&mut self, mut account: Account) -> Result<()> {
        if self.accounts.iter().any(|a| a.id == account.id) {
            account.id = random_id();
        }
        self.accounts.push(account);
        Ok(())
    }

    /// Add an account from an `otpauth://` URI.
    pub fn add_from_uri(&mut self, uri: &str) -> Result<Account> {
        let account = Account::from_parsed(otpauth::parse_uri(uri)?);
        self.add(account.clone())?;
        Ok(account)
    }

    /// Import all `otpauth://` URIs from text (one per line); returns the count added.
    pub fn import_uris(&mut self, text: &str) -> Result<usize> {
        let parsed = otpauth::parse_uri_list(text)?;
        let count = parsed.len();
        for item in parsed {
            self.add(Account::from_parsed(item))?;
        }
        Ok(count)
    }

    /// Remove an account by ID or name prefix; returns the removed account.
    pub fn remove(&mut self, key: &str) -> Result<Account> {
        let index = self.find_index(key)?;
        Ok(self.accounts.remove(index))
    }

    /// Update issuer and label of an account.
    pub fn rename(&mut self, key: &str, issuer: &str, label: &str) -> Result<()> {
        let index = self.find_index(key)?;
        self.accounts[index].issuer = issuer.to_owned();
        self.accounts[index].label = label.to_owned();
        self.accounts[index].updated_at = now();
        Ok(())
    }

    /// Look up an account by ID, `issuer:label`, or unambiguous name substring.
    pub fn get(&self, key: &str) -> Result<&Account> {
        let index = self.find_index(key)?;
        Ok(&self.accounts[index])
    }

    /// Generate a code without mutating vault state.
    pub fn code(&self, key: &str, timestamp: u64) -> Result<OtpCode> {
        self.get(key)?.otp.code(timestamp)
    }

    /// Generate a code and record usage (advances the counter for HOTP).
    pub fn consume(&mut self, key: &str, timestamp: u64) -> Result<OtpCode> {
        let index = self.find_index(key)?;
        let code = self.accounts[index].otp.code(timestamp)?;
        if let OtpKind::Hotp { counter } = &mut self.accounts[index].otp.kind {
            *counter += 1;
        }
        self.accounts[index].used_count += 1;
        self.accounts[index].last_used_at = Some(timestamp);
        self.accounts[index].updated_at = timestamp;
        Ok(code)
    }

    /// Export all accounts as `otpauth://` URIs.
    pub fn export_uris(&self) -> Result<Vec<String>> {
        self.accounts
            .iter()
            .map(|a| otpauth::build_uri(&a.issuer, &a.label, &a.otp))
            .collect()
    }

    /// Plaintext JSON backup. Handle with care: contains unencrypted secrets.
    pub fn export_json(&self) -> Result<String> {
        serde_json::to_string_pretty(&VaultData {
            schema: default_schema(),
            accounts: self.accounts.clone(),
        })
        .map_err(Into::into)
    }

    /// Merge accounts from a plaintext JSON backup; returns the number added.
    pub fn import_json(&mut self, json: &str) -> Result<usize> {
        let data: VaultData = serde_json::from_str(json)?;
        let count = data.accounts.len();
        for account in data.accounts {
            self.add(account)?;
        }
        Ok(count)
    }

    fn find_index(&self, key: &str) -> Result<usize> {
        let needle = key.trim();
        if let Some(index) = self.accounts.iter().position(|a| a.id == needle) {
            return Ok(index);
        }
        if let Some(index) = self
            .accounts
            .iter()
            .position(|a| a.display_name().eq_ignore_ascii_case(needle))
        {
            return Ok(index);
        }
        // Support `issuer:label` syntax in addition to display names.
        if let Some((issuer, label)) = needle.split_once(':')
            && let Some(index) = self.accounts.iter().position(|a| {
                a.issuer.eq_ignore_ascii_case(issuer.trim())
                    && a.label.eq_ignore_ascii_case(label.trim())
            })
        {
            return Ok(index);
        }
        let matches: Vec<usize> = self
            .accounts
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                a.display_name()
                    .to_lowercase()
                    .contains(&needle.to_lowercase())
            })
            .map(|(i, _)| i)
            .collect();
        match matches.len() {
            0 => Err(Error::AccountNotFound(needle.to_owned())),
            1 => Ok(matches[0]),
            _ => Err(Error::AccountNotFound(format!(
                "'{needle}' matches {} accounts; use an ID instead",
                matches.len()
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::otp::{Algorithm, Secret};

    fn fast_vault(path: impl Into<PathBuf>) -> Vault {
        let mut v = Vault::new(path);
        v.set_kdf(KdfParams {
            memory_kib: 32,
            time_cost: 1,
            parallelism: 1,
        });
        v
    }

    fn sample_account(issuer: &str, label: &str) -> Account {
        Account::new(
            issuer,
            label,
            OtpConfig::new(
                Secret::from_base32("JBSWY3DPEHPK3PXP").unwrap(),
                Algorithm::Sha1,
                6,
                OtpKind::Totp { period: 30 },
            )
            .unwrap(),
        )
    }

    #[test]
    fn vault_save_open_and_mutate() {
        let dir = std::env::temp_dir().join(format!("easy2fa-test-{}", random_id()));
        let path = dir.join("vault.e2fa");
        let mut vault = fast_vault(&path);
        let account = sample_account("GitHub", "octocat");
        let id = account.id.clone();
        vault.add(account).unwrap();
        vault.save("master-password").unwrap();

        let mut loaded = Vault::open(&path, "master-password").unwrap();
        assert_eq!(loaded.accounts().len(), 1);
        assert_eq!(loaded.code(&id, 1_000_000).unwrap().value.len(), 6);
        assert!(Vault::open(&path, "bad").is_err());

        loaded.rename(&id, "GitHub", "octocat-work").unwrap();
        loaded.save("master-password").unwrap();
        let mut reloaded = Vault::open(&path, "master-password").unwrap();
        assert_eq!(reloaded.get(&id).unwrap().label, "octocat-work");
        assert_eq!(reloaded.remove(&id).unwrap().id, id);
        assert!(reloaded.is_empty());

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn import_export_and_hotp_consume() {
        let mut vault = fast_vault("unused.e2fa");
        let count = vault
            .import_uris(
                "otpauth://totp/Google:alice?secret=JBSWY3DPEHPK3PXP\n\
                 otpauth://hotp/Example:bob?secret=JBSWY3DPEHPK3PXP&counter=0\n",
            )
            .unwrap();
        assert_eq!(count, 2);
        let uris = vault.export_uris().unwrap();
        assert_eq!(uris.len(), 2);

        let json = vault.export_json().unwrap();
        let mut other = fast_vault("unused2.e2fa");
        assert_eq!(other.import_json(&json).unwrap(), 2);
        assert_eq!(other.accounts().len(), 2);

        let hotp = other.get("Example:bob").unwrap().id.clone();
        let first = other.consume(&hotp, 1).unwrap();
        let second = other.consume(&hotp, 1).unwrap();
        assert_ne!(first.value, second.value);
        assert_eq!(other.get(&hotp).unwrap().used_count, 2);
    }
}
