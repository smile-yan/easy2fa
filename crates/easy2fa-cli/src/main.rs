//! Cross-platform command-line interface and interactive TUI for easy2fa.

mod tui;

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use easy2fa_core::{
    Account, Algorithm, DEFAULT_VAULT_FILE, OtpConfig, OtpKind, Secret, Vault, now, parse_uri,
};

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, Parser)]
#[command(
    name = "easy2fa",
    version,
    about = "Cross-platform 2FA authenticator (TOTP / HOTP / Steam) with an encrypted vault",
    long_about = None
)]
struct Cli {
    /// Path to the encrypted vault file.
    #[arg(short, long, global = true, env = "EASY2FA_VAULT")]
    vault: Option<PathBuf>,

    /// Master password (prefer interactive input or EASY2FA_PASS for safety).
    #[arg(short, long, global = true, env = "EASY2FA_PASS")]
    password: Option<String>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum KindArg {
    Totp,
    Hotp,
    Steam,
}

#[derive(Debug, Clone, Args)]
struct AddArgs {
    /// otpauth:// URI (or steam:// URI).
    uri: Option<String>,

    /// Service / issuer name.
    #[arg(long)]
    issuer: Option<String>,

    /// Account label, e.g. alice@example.com.
    #[arg(long)]
    label: Option<String>,

    /// Base32-encoded secret key.
    #[arg(long)]
    secret: Option<String>,

    /// OTP algorithm.
    #[arg(long, default_value = "sha1")]
    algorithm: AlgorithmArg,

    /// OTP type (totp, hotp or steam).
    #[arg(long, value_enum)]
    kind: Option<KindArg>,

    /// Number of digits (6-8; Steam uses 5).
    #[arg(long)]
    digits: Option<u32>,

    /// Time step in seconds (TOTP / Steam).
    #[arg(long, default_value_t = 30)]
    period: u64,

    /// Initial counter (HOTP).
    #[arg(long, default_value_t = 0)]
    counter: u64,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum AlgorithmArg {
    Sha1,
    Sha256,
    Sha512,
}

impl From<AlgorithmArg> for Algorithm {
    fn from(value: AlgorithmArg) -> Self {
        match value {
            AlgorithmArg::Sha1 => Self::Sha1,
            AlgorithmArg::Sha256 => Self::Sha256,
            AlgorithmArg::Sha512 => Self::Sha512,
        }
    }
}

#[derive(Debug, Clone, Subcommand)]
enum Commands {
    /// Create a new encrypted vault.
    Init,
    /// Add an account from an otpauth:// URI or explicit parameters.
    Add(AddArgs),
    /// List all accounts without generating codes.
    List,
    /// Print the current code for one account.
    Code {
        /// Account ID, "issuer:label" or unique name substring.
        account: String,
        /// Copy the code to the system clipboard instead of printing it.
        #[arg(short, long)]
        copy: bool,
    },
    /// Verify a code entered by the user.
    Verify { account: String, code: String },
    /// Launch the interactive terminal UI.
    Tui,
    /// Import otpauth:// URIs or a JSON backup from a file.
    Import {
        path: PathBuf,
        /// Read from stdin when path is "-".
        #[arg(long)]
        stdin: bool,
    },
    /// Export accounts as otpauth:// URIs or a plaintext JSON backup.
    Export {
        /// Output file (stdout when omitted).
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Output file (positional alias for --output).
        path: Option<PathBuf>,
        /// Export a plaintext JSON backup instead of otpauth:// URIs.
        #[arg(long)]
        json: bool,
    },
    /// Remove an account.
    Remove { account: String },
    /// Rename an account's issuer and label.
    Rename {
        account: String,
        #[arg(long)]
        issuer: String,
        #[arg(long)]
        label: String,
    },
}

fn default_vault_path() -> PathBuf {
    if let Some(path) = env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(path).join("easy2fa").join(DEFAULT_VAULT_FILE);
    }
    #[cfg(windows)]
    if let Some(path) = env::var_os("APPDATA") {
        return PathBuf::from(path).join("easy2fa").join(DEFAULT_VAULT_FILE);
    }
    match env::var_os("HOME") {
        Some(home) => PathBuf::from(home)
            .join(".config")
            .join("easy2fa")
            .join(DEFAULT_VAULT_FILE),
        None => PathBuf::from(DEFAULT_VAULT_FILE),
    }
}

fn read_password(cli: &Cli, confirm: bool) -> AnyResult<String> {
    if let Some(password) = &cli.password {
        return Ok(password.clone());
    }
    let password = rpassword::prompt_password("Master password: ")?;
    if confirm {
        let again = rpassword::prompt_password("Confirm password: ")?;
        if password != again {
            return Err("passwords do not match".into());
        }
    }
    Ok(password)
}

fn open_vault(cli: &Cli, create_if_missing: bool) -> AnyResult<(Vault, String)> {
    let path = cli.vault.clone().unwrap_or_else(default_vault_path);
    let password = read_password(cli, false)?;
    let vault = if path.exists() {
        Vault::open(&path, &password)?
    } else if create_if_missing {
        println!("Creating new vault at {}", path.display());
        Vault::create(&path, &password)?
    } else {
        return Err(format!(
            "vault not found at {}; run `easy2fa init` first",
            path.display()
        )
        .into());
    };
    Ok((vault, password))
}

fn copy_to_clipboard(text: &str) -> AnyResult<()> {
    let mut clipboard = arboard::Clipboard::new()?;
    clipboard.set_text(text)?;
    Ok(())
}

fn build_account(args: &AddArgs) -> AnyResult<Account> {
    if let Some(uri) = &args.uri {
        return Ok(Account::from_parsed(parse_uri(uri)?));
    }
    let secret_str = args
        .secret
        .as_deref()
        .ok_or("provide an otpauth:// URI or --secret")?;
    let secret = Secret::from_base32(secret_str)?;
    let kind = match args.kind {
        Some(KindArg::Hotp) => OtpKind::Hotp {
            counter: args.counter,
        },
        Some(KindArg::Steam) => OtpKind::Steam {
            period: args.period,
        },
        Some(KindArg::Totp) | None if args.digits == Some(5) => OtpKind::Steam {
            period: args.period,
        },
        _ => OtpKind::Totp {
            period: args.period,
        },
    };
    let default_digits = if matches!(kind, OtpKind::Steam { .. }) {
        5
    } else {
        6
    };
    Ok(Account::new(
        args.issuer.clone().unwrap_or_default(),
        args.label.clone().unwrap_or_else(|| "Account".to_owned()),
        OtpConfig::new(
            secret,
            args.algorithm.into(),
            args.digits.unwrap_or(default_digits),
            kind,
        )?,
    ))
}

fn main() -> AnyResult<()> {
    let cli = Cli::parse();
    let command = cli.command.clone().unwrap_or(Commands::Tui);

    match command {
        Commands::Init => {
            let path = cli.vault.clone().unwrap_or_else(default_vault_path);
            if path.exists() {
                return Err(format!("vault already exists at {}", path.display()).into());
            }
            let password = read_password(&cli, true)?;
            let vault = Vault::create(&path, &password)?;
            println!(
                "Created empty vault at {} ({} accounts)",
                path.display(),
                vault.accounts().len()
            );
        }
        Commands::Add(args) => {
            let account = build_account(&args)?;
            let (mut vault, password) = open_vault(&cli, false)?;
            vault.add(account.clone())?;
            vault.save(&password)?;
            println!("Added {} [{}]", account.display_name(), account.id);
        }
        Commands::List => {
            let (vault, _) = open_vault(&cli, false)?;
            if vault.is_empty() {
                println!("Vault is empty. Add an account with `easy2fa add <otpauth://...>`.");
                return Ok(());
            }
            println!(
                "{:<18} {:<28} {:<8} {:<8} ID",
                "ISSUER", "LABEL", "TYPE", "ALGO"
            );
            for account in vault.accounts() {
                println!(
                    "{:<18} {:<28} {:<8} {:<8} {}",
                    account.issuer,
                    account.label,
                    account.kind_name(),
                    account.otp.algorithm.as_str(),
                    account.id
                );
            }
        }
        Commands::Code { account, copy } => {
            let (mut vault, password) = open_vault(&cli, false)?;
            let code = vault.consume(&account, now())?;
            if copy {
                copy_to_clipboard(&code.value)?;
                println!(
                    "Copied code for {} to clipboard",
                    vault.get(&account)?.display_name()
                );
            } else {
                println!("{}", code.value);
            }
            // HOTP counter changes must be persisted.
            if matches!(vault.get(&account)?.otp.kind, OtpKind::Hotp { .. }) {
                vault.save(&password)?;
            }
        }
        Commands::Verify { account, code } => {
            let (mut vault, password) = open_vault(&cli, false)?;
            let timestamp = now();
            let period = vault.get(&account)?.otp.kind.period().unwrap_or(30) as i64;
            let found = (-1..=1i64).any(|delta| {
                let t = timestamp.saturating_add_signed(delta * period);
                vault
                    .code(&account, t)
                    .map(|generated| generated.value == code)
                    .unwrap_or(false)
            });
            if found {
                println!("Code VERIFIED for {}", vault.get(&account)?.display_name());
                let id = vault.get(&account)?.id.clone();
                if matches!(vault.get(&account)?.otp.kind, OtpKind::Hotp { .. }) {
                    vault.consume(&id, timestamp)?;
                    vault.save(&password)?;
                }
            } else {
                println!("Code INVALID");
                std::process::exit(1);
            }
        }
        Commands::Tui => {
            let (vault, password) = open_vault(&cli, false)?;
            tui::run(vault, &password)?;
        }
        Commands::Import { path, stdin } => {
            let text = if stdin || path.as_os_str() == "-" {
                io::read_to_string(io::stdin())?
            } else {
                fs::read_to_string(&path)?
            };
            let (mut vault, password) = open_vault(&cli, false)?;
            let count = if text.trim_start().starts_with('{') {
                vault.import_json(&text)?
            } else {
                vault.import_uris(&text)?
            };
            vault.save(&password)?;
            println!("Imported {count} account(s)");
        }
        Commands::Export { output, path, json } => {
            let output = output.or(path);
            let (vault, _) = open_vault(&cli, false)?;
            let content = if json {
                eprintln!("Warning: JSON export contains unencrypted secrets.");
                vault.export_json()?
            } else {
                vault.export_uris()?.join("\n") + "\n"
            };
            match output {
                Some(path) => {
                    fs::write(&path, &content)?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
                    }
                    println!(
                        "Exported {} account(s) to {}",
                        vault.accounts().len(),
                        path.display()
                    );
                }
                None => {
                    let mut stdout = io::stdout().lock();
                    stdout.write_all(content.as_bytes())?;
                }
            }
        }
        Commands::Remove { account } => {
            let (mut vault, password) = open_vault(&cli, false)?;
            let removed = vault.remove(&account)?;
            vault.save(&password)?;
            println!("Removed {}", removed.display_name());
        }
        Commands::Rename {
            account,
            issuer,
            label,
        } => {
            let (mut vault, password) = open_vault(&cli, false)?;
            vault.rename(&account, &issuer, &label)?;
            vault.save(&password)?;
            println!("Renamed to {issuer} ({label})");
        }
    }
    Ok(())
}
