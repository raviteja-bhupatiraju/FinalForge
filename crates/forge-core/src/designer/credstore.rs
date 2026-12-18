//! The credential store: database passwords kept encrypted, never as plain text.
//!
//! * Where the operating system has a keyring the password goes there: the Secret Service on Linux
//!   (through `secret-tool`), Windows' DPAPI (`ConvertFrom-SecureString`, bound to the user's logon)
//!   on Windows.  The IDE passes the secret on the program's standard input, never on a command line.
//! * Anywhere else (or when the keyring cannot be used) passwords go to an encrypted vault file:
//!   AES-256-GCM, a key derived from the user's master password with PBKDF2-HMAC-SHA256 (600 000
//!   rounds, a random salt), a random nonce per entry, the entry's name as authenticated data so
//!   an entry cannot be moved under another name.  The vault is locked until the master password is
//!   given once per session.
//!
//! Entries are named by connection (`db:<name>`).  [`strip_toml_passwords`] and
//! [`strip_rfm_passwords`] find the plain-text passwords that older files hold, to move them here.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use aes_gcm::aead::{Aead, KeyInit, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

/// PBKDF2 rounds for new vaults (OWASP's 2023 figure for HMAC-SHA256).
pub const ITERATIONS: u32 = 600_000;
const CHECK_NAME: &str = "final-forge-vault-check";

/// The entry name of connection `name`'s password.
pub fn entry_name(connection: &str) -> String {
    format!("db:{}", connection.trim().to_lowercase())
}

// ---- hex ------------------------------------------------------------------------------------

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return Err("the vault file is damaged (bad hex)".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&s[i..i + 2], 16)
                .map_err(|_| "the vault file is damaged (bad hex)".to_string())
        })
        .collect()
}

// ---- the vault ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Sealed {
    nonce: String,
    data: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct VaultFile {
    version: u32,
    kdf: String,
    iterations: u32,
    salt: String,
    check: Sealed,
    entries: BTreeMap<String, Sealed>,
}

/// An encrypted file of secrets.
pub struct Vault {
    path: PathBuf,
    file: VaultFile,
    key: Option<[u8; 32]>,
}

fn derive(master: &str, salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(master.as_bytes(), salt, iterations, &mut key);
    key
}

fn seal(key: &[u8; 32], name: &str, secret: &str) -> Result<Sealed, String> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let nonce = <Aes256Gcm as aes_gcm::aead::AeadCore>::generate_nonce(&mut OsRng);
    let data = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: secret.as_bytes(),
                aad: name.as_bytes(),
            },
        )
        .map_err(|_| "the secret could not be encrypted".to_string())?;
    Ok(Sealed {
        nonce: hex(&nonce),
        data: hex(&data),
    })
}

fn open_sealed(key: &[u8; 32], name: &str, s: &Sealed) -> Result<String, String> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let nonce = unhex(&s.nonce)?;
    if nonce.len() != 12 {
        return Err("the vault file is damaged (bad nonce)".into());
    }
    let plain = cipher
        .decrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &unhex(&s.data)?,
                aad: name.as_bytes(),
            },
        )
        .map_err(|_| "wrong master password, or the vault file was changed".to_string())?;
    String::from_utf8(plain).map_err(|_| "the secret is not text".to_string())
}

impl Vault {
    pub fn exists(path: &Path) -> bool {
        path.is_file()
    }

    /// A new vault protected by `master`, written to `path` (unlocked).
    pub fn create(path: &Path, master: &str, iterations: u32) -> Result<Vault, String> {
        if master.is_empty() {
            return Err("the master password is empty".into());
        }
        let salt: [u8; 32] = Aes256Gcm::generate_key(OsRng).into();
        let key = derive(master, &salt, iterations);
        let file = VaultFile {
            version: 1,
            kdf: "pbkdf2-hmac-sha256".into(),
            iterations,
            salt: hex(&salt),
            check: seal(&key, CHECK_NAME, "ok")?,
            entries: BTreeMap::new(),
        };
        let v = Vault {
            path: path.to_path_buf(),
            file,
            key: Some(key),
        };
        v.save()?;
        Ok(v)
    }

    /// An existing vault, locked.
    pub fn open(path: &Path) -> Result<Vault, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let file: VaultFile = serde_json::from_str(&text)
            .map_err(|e| format!("{} is not a vault file: {e}", path.display()))?;
        if file.version != 1 || file.kdf != "pbkdf2-hmac-sha256" {
            return Err(format!(
                "{} was made by another version of Final Forge",
                path.display()
            ));
        }
        // A damaged or hostile file must not make unlocking spin for minutes.
        if file.iterations < 1 || file.iterations > 20_000_000 {
            return Err(format!("{} is damaged", path.display()));
        }
        Ok(Vault {
            path: path.to_path_buf(),
            file,
            key: None,
        })
    }

    pub fn is_unlocked(&self) -> bool {
        self.key.is_some()
    }

    pub fn unlock(&mut self, master: &str) -> Result<(), String> {
        let key = derive(master, &unhex(&self.file.salt)?, self.file.iterations);
        open_sealed(&key, CHECK_NAME, &self.file.check)
            .map_err(|_| "Wrong master password.".to_string())?;
        self.key = Some(key);
        Ok(())
    }

    pub fn lock(&mut self) {
        self.key = None;
    }

    fn key(&self) -> Result<&[u8; 32], String> {
        self.key
            .as_ref()
            .ok_or_else(|| "the credential store is locked".to_string())
    }

    pub fn names(&self) -> Vec<String> {
        self.file.entries.keys().cloned().collect()
    }

    pub fn get(&self, name: &str) -> Result<Option<String>, String> {
        let key = self.key()?;
        self.file
            .entries
            .get(name)
            .map(|s| open_sealed(key, name, s))
            .transpose()
    }

    pub fn set(&mut self, name: &str, secret: &str) -> Result<(), String> {
        let sealed = seal(self.key()?, name, secret)?;
        self.file.entries.insert(name.to_string(), sealed);
        self.save()
    }

    pub fn remove(&mut self, name: &str) -> Result<(), String> {
        self.key()?;
        if self.file.entries.remove(name).is_some() {
            self.save()?;
        }
        Ok(())
    }

    /// Written to a temporary file first, then renamed over the vault; readable by the user only.
    fn save(&self) -> Result<(), String> {
        if let Some(d) = self.path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        let body = serde_json::to_string_pretty(&self.file).map_err(|e| e.to_string())? + "\n";
        // Created with 0600 from the start (no window where the file is world-readable).
        ccl::fsutil::write_atomic_private(&self.path, body.as_bytes())
            .map_err(|e| format!("{}: {e}", self.path.display()))
    }
}

// ---- the operating system's keyring ----------------------------------------------------------

/// A keyring of the operating system.
pub trait Keyring: Send {
    fn label(&self) -> &'static str;
    fn get(&self, name: &str) -> Result<Option<String>, String>;
    fn set(&self, name: &str, secret: &str) -> Result<(), String>;
    fn remove(&self, name: &str) -> Result<(), String>;
}

struct Output {
    code: i32,
    out: String,
    err: String,
}

/// Runs `program`, writes `input` to its standard input (secrets never go on a command line).
fn run(program: &str, args: &[&str], input: &str) -> Result<Output, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    forge_kit::workflow::hide_console(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not start {program}: {e}"))?;
    if let Some(mut s) = child.stdin.take() {
        let _ = s.write_all(input.as_bytes());
    }
    // Both pipes are drained at once (a full stderr pipe must not block the child), and the
    // child is killed when it does not answer in time (DB-26).
    fn drain<R: Read + Send + 'static>(r: Option<R>) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut r) = r {
                let _ = r.read_to_string(&mut s);
            }
            s
        })
    }
    let (o, e) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} did not answer"));
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(10)),
            Err(e) => return Err(e.to_string()),
        }
    };
    Ok(Output {
        code: status.code().unwrap_or(-1),
        out: o.join().unwrap_or_default(),
        err: e.join().unwrap_or_default(),
    })
}

/// The Secret Service (GNOME Keyring, KWallet) through `secret-tool`.
pub struct SecretTool;

impl SecretTool {
    /// Whether `secret-tool` runs and a session bus answers (a lookup of nothing is "not found", no error text).
    pub fn available() -> bool {
        run(
            "secret-tool",
            &["lookup", "service", "final-forge", "account", "__probe__"],
            "",
        )
        .is_ok_and(|o| o.code == 1 && o.err.trim().is_empty() && o.out.is_empty())
    }
}

impl Keyring for SecretTool {
    fn label(&self) -> &'static str {
        "the system keyring (Secret Service)"
    }
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        let o = run(
            "secret-tool",
            &["lookup", "service", "final-forge", "account", name],
            "",
        )?;
        match o.code {
            0 => Ok(Some(o.out)),
            1 if o.err.trim().is_empty() => Ok(None),
            _ => Err(o.err.trim().to_string()),
        }
    }
    fn set(&self, name: &str, secret: &str) -> Result<(), String> {
        let label = format!("Final Forge: {name}");
        let o = run(
            "secret-tool",
            &[
                "store",
                "--label",
                &label,
                "service",
                "final-forge",
                "account",
                name,
            ],
            secret,
        )?;
        if o.code == 0 {
            Ok(())
        } else {
            Err(o.err.trim().to_string())
        }
    }
    fn remove(&self, name: &str) -> Result<(), String> {
        run(
            "secret-tool",
            &["clear", "service", "final-forge", "account", name],
            "",
        )
        .map(|_| ())
    }
}

/// Windows' data protection (DPAPI): each secret is encrypted for the user's logon by
/// `ConvertFrom-SecureString`; the encrypted blobs are kept in a file beside the settings.
pub struct Dpapi {
    file: PathBuf,
}

impl Dpapi {
    pub fn new(dir: &Path) -> Dpapi {
        Dpapi {
            file: dir.join("credentials.dpapi.json"),
        }
    }

    pub fn available() -> bool {
        cfg!(windows)
            && run(
                "powershell",
                &[
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "$PSVersionTable.PSVersion.Major",
                ],
                "",
            )
            .is_ok_and(|o| o.code == 0)
    }

    /// The saved blobs: a missing file is none; an unreadable or damaged one is an error, so
    /// that a later `set` does not overwrite the other passwords with a file of one (DB-26).
    fn read(&self) -> Result<BTreeMap<String, String>, String> {
        match std::fs::read_to_string(&self.file) {
            Ok(t) => serde_json::from_str(&t)
                .map_err(|e| format!("{} is damaged: {e}", self.file.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(format!("{} is damaged: {e}", self.file.display())),
        }
    }

    fn write(&self, m: &BTreeMap<String, String>) -> Result<(), String> {
        if let Some(d) = self.file.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(m).map_err(|e| e.to_string())?;
        let tmp = self.file.with_extension("json.tmp");
        std::fs::write(&tmp, text)
            .and_then(|_| std::fs::rename(&tmp, &self.file))
            .map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                format!("{}: {e}", self.file.display())
            })
    }

    fn ps(script: &str, input: &str) -> Result<String, String> {
        let o = run(
            "powershell",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script,
            ],
            input,
        )?;
        if o.code == 0 {
            Ok(o.out.trim_end_matches(['\r', '\n']).to_string())
        } else {
            Err(o.err.trim().to_string())
        }
    }
}

/// PowerShell: the hex text on standard input as the UTF-8 string `$p`.  Hex keeps the secret
/// independent of the console's code page (DB-26).
const PS_UNHEX: &str = "$h = [Console]::In.ReadToEnd().Trim(); $b = [byte[]]::new([int]($h.Length / 2)); for ($i = 0; $i -lt $b.Length; $i++) { $b[$i] = [Convert]::ToByte($h.Substring(2 * $i, 2), 16) }; $p = [Text.Encoding]::UTF8.GetString($b); ";

impl Keyring for Dpapi {
    fn label(&self) -> &'static str {
        "Windows data protection (DPAPI)"
    }
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        let Some(blob) = self.read()?.remove(name) else {
            return Ok(None);
        };
        let h = Dpapi::ps(
            "$b = [Console]::In.ReadToEnd().Trim(); $s = ConvertTo-SecureString -String $b; $pw = [System.Net.NetworkCredential]::new('', $s).Password; ([Text.Encoding]::UTF8.GetBytes($pw) | ForEach-Object { $_.ToString('x2') }) -join ''",
            &blob,
        )?;
        let bytes = unhex(h.trim())?;
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| "the saved password could not be decoded".to_string())
    }
    fn set(&self, name: &str, secret: &str) -> Result<(), String> {
        let mut m = self.read()?;
        let script = format!(
            "{PS_UNHEX}ConvertTo-SecureString -String $p -AsPlainText -Force | ConvertFrom-SecureString"
        );
        let blob = Dpapi::ps(&script, &hex(secret.as_bytes()))?;
        m.insert(name.to_string(), blob);
        self.write(&m)
    }
    fn remove(&self, name: &str) -> Result<(), String> {
        let mut m = self.read()?;
        if m.remove(name).is_some() {
            self.write(&m)?;
        }
        Ok(())
    }
}

/// The operating system's keyring, when there is one.
pub fn os_keyring(dir: &Path) -> Option<Box<dyn Keyring>> {
    if cfg!(windows) {
        return Dpapi::available().then(|| Box::new(Dpapi::new(dir)) as Box<dyn Keyring>);
    }
    if cfg!(target_os = "linux") && SecretTool::available() {
        return Some(Box::new(SecretTool));
    }
    None
}

// ---- the store ---------------------------------------------------------------------------

/// Where passwords are kept now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Storage {
    Keyring(&'static str),
    Vault { locked: bool, exists: bool },
}

/// Passwords by entry name: the keyring if there is one, else the vault.
pub struct CredStore {
    vault_path: PathBuf,
    keyring: Option<Box<dyn Keyring>>,
    vault: Option<Vault>,
    cache: HashMap<String, Option<String>>,
    iterations: u32,
    /// No per-user folder is known (no HOME or APPDATA): nothing is written, passwords live only
    /// as long as the process, and saving them says so (instead of losing them silently).
    ephemeral: bool,
}

impl CredStore {
    pub fn new(dir: &Path, keyring: Option<Box<dyn Keyring>>) -> CredStore {
        let vault_path = dir.join("credentials.vault.json");
        let vault = if keyring.is_none() {
            Vault::open(&vault_path).ok()
        } else {
            None
        };
        CredStore {
            vault_path,
            keyring,
            vault,
            cache: HashMap::new(),
            iterations: ITERATIONS,
            ephemeral: false,
        }
    }

    /// A store that keeps passwords in memory only, for a machine without a per-user folder.
    pub fn ephemeral() -> CredStore {
        let mut s = CredStore::new(Path::new(""), None);
        s.ephemeral = true;
        s
    }

    /// Whether passwords are lost when the program ends.
    pub fn is_ephemeral(&self) -> bool {
        self.ephemeral
    }

    pub fn storage(&self) -> Storage {
        match &self.keyring {
            Some(k) => Storage::Keyring(k.label()),
            None => Storage::Vault {
                locked: !self.vault.as_ref().is_some_and(Vault::is_unlocked),
                exists: Vault::exists(&self.vault_path),
            },
        }
    }

    /// A line for the user: where passwords are kept.
    pub fn describe(&self) -> String {
        if self.ephemeral {
            return "No per-user folder is available (no HOME or APPDATA): passwords are kept for this session only and are not saved.".into();
        }
        match self.storage() {
            Storage::Keyring(l) => format!("Passwords are kept in {l}."),
            Storage::Vault { locked: true, exists: true } => "Passwords are kept in an encrypted file; it is locked (the master password unlocks it).".into(),
            Storage::Vault { locked: true, exists: false } => "Passwords will be kept in an encrypted file protected by a master password you choose.".into(),
            Storage::Vault { .. } => "Passwords are kept in an encrypted file (unlocked for this session).".into(),
        }
    }

    pub fn needs_unlock(&self) -> bool {
        matches!(self.storage(), Storage::Vault { locked: true, .. })
    }

    pub fn has_vault(&self) -> bool {
        Vault::exists(&self.vault_path)
    }

    /// Unlocks the vault with `master`; with no vault yet, makes one protected by it.
    pub fn unlock(&mut self, master: &str) -> Result<(), String> {
        if self.keyring.is_some() {
            return Ok(());
        }
        if self.vault.is_none() {
            self.vault = Some(if Vault::exists(&self.vault_path) {
                Vault::open(&self.vault_path)?
            } else {
                Vault::create(&self.vault_path, master, self.iterations)?
            });
        }
        let v = self.vault.as_mut().ok_or("no vault")?;
        if v.is_unlocked() {
            Ok(())
        } else {
            v.unlock(master)
        }
    }

    pub fn lock(&mut self) {
        if let Some(v) = &mut self.vault {
            v.lock();
        }
        self.cache.clear();
    }

    /// The password of entry `name`; `Err` when the store is locked or broken.
    pub fn get(&mut self, name: &str) -> Result<Option<String>, String> {
        if let Some(c) = self.cache.get(name) {
            return Ok(c.clone());
        }
        let v = match (&self.keyring, &self.vault) {
            (Some(k), _) => k.get(name)?,
            (None, Some(v)) => v.get(name)?,
            (None, None) if !Vault::exists(&self.vault_path) => None,
            (None, None) => return Err("the credential store is locked".into()),
        };
        self.cache.insert(name.to_string(), v.clone());
        Ok(v)
    }

    pub fn set(&mut self, name: &str, secret: &str) -> Result<(), String> {
        if self.ephemeral {
            // Usable until the program ends, but never written: the caller is told.
            self.cache
                .insert(name.to_string(), Some(secret.to_string()));
            return Err("the password could not be saved: no per-user folder is available (no HOME or APPDATA); it is kept for this session only".into());
        }
        match (&self.keyring, &mut self.vault) {
            (Some(k), _) => k.set(name, secret)?,
            (None, Some(v)) => v.set(name, secret)?,
            (None, None) => return Err("the credential store is locked".into()),
        }
        self.cache
            .insert(name.to_string(), Some(secret.to_string()));
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<(), String> {
        match (&self.keyring, &mut self.vault) {
            (Some(k), _) => k.remove(name)?,
            (None, Some(v)) => v.remove(name)?,
            (None, None) => {}
        }
        self.cache.insert(name.to_string(), None);
        Ok(())
    }
}

// ---- the IDE's one store -------------------------------------------------------------------

static STORE: Mutex<Option<CredStore>> = Mutex::new(None);

/// Where the vault and the keyring's files live: beside the IDE's settings.
pub fn default_dir() -> Option<PathBuf> {
    super::shared::default_settings_file().and_then(|f| f.parent().map(Path::to_path_buf))
}

/// Runs `f` on the IDE's store, made on first use.
pub fn with<R>(f: impl FnOnce(&mut CredStore) -> R) -> R {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    let s = g.get_or_insert_with(|| {
        // No per-user folder: a store that says so when asked to save, not a fresh temporary
        // folder per run that silently forgets (f-io).
        match default_dir() {
            Some(dir) => CredStore::new(&dir, os_keyring(&dir)),
            None => CredStore::ephemeral(),
        }
    });
    f(s)
}

/// Replaces the IDE's store (tests give it a store of their own); the old one.
#[doc(hidden)]
pub fn replace_store(store: CredStore) -> Option<CredStore> {
    STORE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace(store)
}

/// Connection `name`'s stored password; `None` when there is none or the store is locked (no prompt).
pub fn lookup(connection: &str) -> Option<String> {
    with(|s| s.get(&entry_name(connection))).ok().flatten()
}

/// Keeps `password` for connection `name`.
pub fn save(connection: &str, password: &str) -> Result<(), String> {
    with(|s| {
        if password.is_empty() {
            s.remove(&entry_name(connection))
        } else {
            s.set(&entry_name(connection), password)
        }
    })
}

pub fn forget(connection: &str) {
    let _ = with(|s| s.remove(&entry_name(connection)));
}

/// Asks for the master password until the store is open (three tries); `false`: the user gave up.
pub fn ensure_unlocked(app: &mut ccl::app::App) -> bool {
    if !with(|s| s.needs_unlock()) {
        return true;
    }
    let creating = !with(|s| s.has_vault());
    for _ in 0..3 {
        let prompt = if creating {
            "Choose a master password for the encrypted credential store (8 characters or more):"
        } else {
            "Master password of the credential store:"
        };
        let master = ccl::dialogs::password_box(app, "Credential Store", prompt);
        if master.is_empty() {
            return false;
        }
        if creating {
            if master.chars().count() < 8 {
                app.show_message("The master password needs at least 8 characters.");
                continue;
            }
            if ccl::dialogs::password_box(app, "Credential Store", "Repeat the master password:")
                != master
            {
                app.show_message("The two passwords differ.");
                continue;
            }
        }
        match with(|s| s.unlock(&master)) {
            Ok(()) => return true,
            Err(e) => app.show_message(&e),
        }
    }
    false
}

// ---- passwords older files hold in the clear -------------------------------------------------

fn unquote(v: &str) -> Option<String> {
    let v = v.trim();
    let q = v.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let mut out = String::new();
    let mut esc = false;
    for c in v[1..].chars() {
        if q == '"' && esc {
            out.push(c);
            esc = false;
        } else if q == '"' && c == '\\' {
            esc = true;
        } else if c == q {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

/// `text` (a `connections.toml`) without its `Password = "..."` lines, and those passwords with the
/// name of the `[section]` they were in.  `PasswordEnv` stays.
pub fn strip_toml_passwords(text: &str) -> (String, Vec<(String, String)>) {
    let (mut out, mut found, mut section) = (String::new(), Vec::new(), String::new());
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if let Some(name) = t.strip_prefix('[').and_then(|r| r.split(']').next()) {
            section = name.trim().trim_matches('"').to_string();
        } else if let Some((k, v)) = t.split_once('=') {
            let key: String = k
                .trim()
                .trim_matches('"')
                .chars()
                .filter(|c| *c != '_' && *c != ' ')
                .flat_map(char::to_lowercase)
                .collect();
            if key == "password"
                && let Some(p) = unquote(v)
            {
                if !p.is_empty() && !section.is_empty() {
                    found.push((section.clone(), p));
                }
                continue;
            }
        }
        out.push_str(line);
    }
    (out, found)
}

/// `text` (a form or data module `.rfm`) with every `Password = '...'` emptied, and the passwords
/// with the component they belong to (`object Name: Class`).
pub fn strip_rfm_passwords(text: &str) -> (String, Vec<(String, String)>) {
    let (mut out, mut found, mut component) = (String::new(), Vec::new(), String::new());
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if let Some(rest) = t
            .strip_prefix("object ")
            .or_else(|| t.strip_prefix("inherited "))
        {
            component = rest.split(':').next().unwrap_or("").trim().to_string();
        }
        if let Some((k, v)) = t.split_once('=')
            && k.trim().eq_ignore_ascii_case("Password")
            && let Some(p) = unquote(v)
            && !p.is_empty()
        {
            found.push((component.clone(), p));
            let indent = &line[..line.len() - t.len()];
            let eol = if line.ends_with("\r\n") {
                "\r\n"
            } else if line.ends_with('\n') {
                "\n"
            } else {
                ""
            };
            out.push_str(&format!("{indent}Password = ''{eol}"));
            continue;
        }
        out.push_str(line);
    }
    (out, found)
}

/// Moves the plain-text passwords of a `connections.toml` text into `store`: the text without them,
/// and the names of the connections whose password was moved.  The store is written first; an error
/// leaves the text as it was.
pub fn move_toml_passwords(
    text: &str,
    store: &mut CredStore,
) -> Result<(String, Vec<String>), String> {
    let (clean, found) = strip_toml_passwords(text);
    for (section, pw) in &found {
        store.set(&entry_name(section), pw)?;
    }
    Ok((clean, found.into_iter().map(|(s, _)| s).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs-cred-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_damaged_dpapi_file_is_not_overwritten() {
        // DB-26
        let dir = temp("dpapi");
        let d = Dpapi::new(&dir);
        assert!(d.read().unwrap().is_empty(), "no file is no entries");
        std::fs::write(&d.file, "{ not json").unwrap();
        assert!(d.read().unwrap_err().contains("is damaged"));
        assert!(d.remove("x").is_err());
        assert!(d.set("x", "y").is_err());
        assert_eq!(std::fs::read_to_string(&d.file).unwrap(), "{ not json");
        let mut m = BTreeMap::new();
        m.insert("a".to_string(), "blob".to_string());
        std::fs::remove_file(&d.file).unwrap();
        d.write(&m).unwrap();
        assert_eq!(d.read().unwrap(), m);
    }

    #[test]
    fn a_vault_round_trips_and_keeps_no_plain_text() {
        let dir = temp("vault");
        let path = dir.join("v.json");
        let mut v = Vault::create(&path, "correct horse", 1000).unwrap();
        v.set("db:shop", "s3cret-Pass").unwrap();
        v.set("db:other", "päss wörd").unwrap();
        assert_eq!(v.get("db:shop").unwrap().as_deref(), Some("s3cret-Pass"));
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(
            !raw.contains("s3cret") && !raw.contains("päss"),
            "plain text in the file: {raw}"
        );
        // Locked after a reopen; the wrong master fails, the right one opens.
        let mut again = Vault::open(&path).unwrap();
        assert!(again.get("db:shop").is_err(), "locked");
        assert!(again.unlock("wrong").is_err());
        assert!(!again.is_unlocked());
        again.unlock("correct horse").unwrap();
        assert_eq!(again.get("db:other").unwrap().as_deref(), Some("päss wörd"));
        assert_eq!(again.get("db:missing").unwrap(), None);
        assert_eq!(again.names(), ["db:other", "db:shop"]);
        again.remove("db:shop").unwrap();
        assert_eq!(
            Vault::open(&path)
                .map(|mut v| v.unlock("correct horse").map(|_| v.get("db:shop").unwrap()))
                .unwrap()
                .unwrap(),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nonces_are_fresh_and_entries_cannot_be_moved_or_changed() {
        let dir = temp("tamper");
        let path = dir.join("v.json");
        let mut v = Vault::create(&path, "master-pass", 1000).unwrap();
        v.set("db:a", "same").unwrap();
        v.set("db:b", "same").unwrap();
        assert_ne!(
            v.file.entries["db:a"], v.file.entries["db:b"],
            "the same secret seals differently"
        );
        // Move a's ciphertext under b's name: the name is authenticated, so it does not open.
        let moved = v.file.entries["db:a"].clone();
        v.file.entries.insert("db:c".into(), moved);
        assert!(v.get("db:c").is_err());
        // Flip a bit of the ciphertext.
        let mut broken = v.file.entries["db:a"].clone();
        let flipped = if broken.data.starts_with('0') {
            "1"
        } else {
            "0"
        };
        broken.data.replace_range(0..1, flipped);
        v.file.entries.insert("db:a".into(), broken);
        assert!(v.get("db:a").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct Fake(std::cell::RefCell<HashMap<String, String>>);
    impl Keyring for Fake {
        fn label(&self) -> &'static str {
            "a fake keyring"
        }
        fn get(&self, n: &str) -> Result<Option<String>, String> {
            Ok(self.0.borrow().get(n).cloned())
        }
        fn set(&self, n: &str, s: &str) -> Result<(), String> {
            self.0.borrow_mut().insert(n.into(), s.into());
            Ok(())
        }
        fn remove(&self, n: &str) -> Result<(), String> {
            self.0.borrow_mut().remove(n);
            Ok(())
        }
    }

    #[test]
    fn the_keyring_is_used_when_there_is_one_and_the_vault_otherwise() {
        let dir = temp("store");
        let mut s = CredStore::new(&dir, Some(Box::new(Fake(Default::default()))));
        assert_eq!(s.storage(), Storage::Keyring("a fake keyring"));
        assert!(!s.needs_unlock());
        s.set(&entry_name("Shop "), "pw").unwrap();
        assert_eq!(s.get("db:shop").unwrap().as_deref(), Some("pw"));
        s.remove("db:shop").unwrap();
        assert_eq!(s.get("db:shop").unwrap(), None);
        // No keyring: a vault, locked until the master password, made on the first unlock.
        let dir2 = temp("store2");
        let mut s = CredStore::new(&dir2, None);
        s.iterations = 1000;
        assert!(s.needs_unlock() && !s.has_vault());
        assert_eq!(s.get("db:x").unwrap(), None, "no vault: nothing stored");
        assert!(s.set("db:x", "pw").is_err(), "locked");
        s.unlock("a master pass").unwrap();
        s.set("db:x", "pw").unwrap();
        assert!(s.describe().contains("unlocked"));
        let mut next = CredStore::new(&dir2, None);
        assert!(next.get("db:x").is_err(), "a new session starts locked");
        assert!(next.unlock("nope").is_err());
        next.unlock("a master pass").unwrap();
        assert_eq!(next.get("db:x").unwrap().as_deref(), Some("pw"));
        next.lock();
        assert!(next.needs_unlock());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    #[test]
    fn plain_text_passwords_are_found_and_taken_out_of_files() {
        let toml = "# defs\n[Shop]\nengine = \"postgres\"\nUserName = \"app\"\nPassword = \"p\\\"w # x\" # note\nPasswordEnv = \"SHOP_PW\"\n\n[Other]\nengine = \"mysql\"\npassword = 'plain'\n[Empty]\nPassword = \"\"\n";
        let (clean, found) = strip_toml_passwords(toml);
        assert_eq!(
            found,
            [
                ("Shop".to_string(), "p\"w # x".to_string()),
                ("Other".to_string(), "plain".to_string())
            ]
        );
        assert!(
            !clean.contains("plain") && !clean.contains("p\\\"w"),
            "{clean}"
        );
        assert!(
            clean.contains("PasswordEnv = \"SHOP_PW\"") && clean.contains("UserName = \"app\""),
            "{clean}"
        );
        let rfm = "object Conn: PostgresConnection\n  HostName = 'db'\n  Password = 'hunter2'\n  UserName = 'u'\nend\nobject Other: MySQLConnection\r\n  Password = ''\r\nend\n";
        let (clean, found) = strip_rfm_passwords(rfm);
        assert_eq!(found, [("Conn".to_string(), "hunter2".to_string())]);
        assert!(
            !clean.contains("hunter2")
                && clean.contains("  Password = ''\n")
                && clean.contains("HostName = 'db'"),
            "{clean}"
        );
    }
    #[test]
    fn moving_passwords_leaves_the_text_without_them_and_the_store_with_them() {
        let dir = temp("move");
        let mut s = CredStore::new(&dir, Some(Box::new(Fake(Default::default()))));
        let (clean, names) =
            move_toml_passwords("[Shop]\nPassword = \"pw1\"\nengine = \"mysql\"\n", &mut s)
                .unwrap();
        assert_eq!(names, ["Shop"]);
        assert_eq!(clean, "[Shop]\nengine = \"mysql\"\n");
        assert_eq!(s.get("db:shop").unwrap().as_deref(), Some("pw1"));
        // A locked store fails before anything is taken out of the text.
        let mut locked = CredStore::new(&temp("move2"), None);
        assert!(move_toml_passwords("[A]\nPassword = \"x\"\n", &mut locked).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod ephemeral_tests {
    use super::*;

    #[test]
    fn an_ephemeral_store_says_it_does_not_save() {
        let mut s = CredStore::ephemeral();
        assert!(s.set("a", "secret").is_err());
        assert_eq!(s.get("a").unwrap().as_deref(), Some("secret"));
        assert!(s.describe().contains("not saved"));
    }
}
