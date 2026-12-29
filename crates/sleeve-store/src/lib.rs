//! Sleeve's settings: which server, which user, and the credential that opens
//! it.
//!
//! Where the bytes live is the caller's business, and there are two answers:
//!
//! * **A vault** — on Android the host app (`apps/android`) keeps the record in
//!   a value encrypted with an AES-GCM key that never leaves the Android
//!   Keystore, and hands this crate only an opaque string.
//! * **A file** — `connection.json` in the app's private data directory,
//!   readable only by that app's uid (0600). This is the fallback where no
//!   vault exists: the plain `nsh package` runtime on a phone, a desktop, the
//!   tests.
//!
//! [`resolve`] is the whole of the decision between them, as a pure function:
//! it says which copy wins, whether the `password` has to be written into the vault
//! (migration off a phone that was already connected), and whether the
//! plaintext file has to go. The caller does the I/O; this crate never
//! touches a vault, so it stays testable with `cargo test`.
//!
//! [`Connection`]'s `Debug` redacts the credential, and nothing here logs, so
//! a log line cannot leak one. A record that cannot be read is not an error to
//! shout about: a missing, corrupt or unreadable record means "not connected
//! yet", which the app shows as exactly that.

use std::fmt;
use std::path::{Path, PathBuf};

/// What Sleeve needs to reach a server, as the listener typed it.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Connection {
    /// The server's address, with or without a scheme.
    pub server: String,
    /// The user name.
    pub user: String,
    /// The API key, the recommended credential. Empty when the listener
    /// signs in with a password instead.
    pub api_key: String,
    /// The account's password, used as a salted token when no API key was
    /// given. Empty when an API key was.
    pub password: String,
}

impl Connection {
    /// Whether there is enough here to try a connection at all.
    pub fn is_complete(&self) -> bool {
        !self.server.trim().is_empty()
            && !self.user.trim().is_empty()
            && (!self.api_key.trim().is_empty() || !self.password.is_empty())
    }

    /// Whether the API key is what will be sent.
    pub fn uses_api_key(&self) -> bool {
        !self.api_key.trim().is_empty()
    }
}

impl fmt::Debug for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connection")
            .field("server", &self.server)
            .field("user", &self.user)
            .field("api_key", &redacted(&self.api_key))
            .field("password", &redacted(&self.password))
            .finish()
    }
}

/// A credential as a log line may show it: whether there is one, not what it
/// is.
fn redacted(value: &str) -> &'static str {
    if value.trim().is_empty() {
        "(none)"
    } else {
        "(set)"
    }
}

/// The key the connection is kept under, in a vault or a settings file.
pub const CONNECTION_KEY: &str = "connection";

/// The file's name inside the app's data directory: the fallback store, and
/// where a build from before the vault kept its credentials.
pub const FILE_NAME: &str = "connection.json";

/// A connection as the bytes a vault holds, or the text of the file.
///
/// One encoding for both: a record written by the file store has to be
/// readable by the vault (migration) and the other way round.
pub fn encode(connection: &Connection) -> String {
    let json = serde_json::json!({
        "server": connection.server,
        "user": connection.user,
        "apiKey": connection.api_key,
        "password": connection.password,
    });
    serde_json::to_string(&json).unwrap_or_default()
}

/// The connection those bytes hold, when they hold one.
///
/// A record that is not JSON, that lost its shape, or that names no server is
/// no connection: the app then asks for the settings again instead of failing
/// to start.
pub fn decode(text: &str) -> Option<Connection> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let text_of = |key: &str| {
        value
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let connection = Connection {
        server: text_of("server"),
        user: text_of("user"),
        api_key: text_of("apiKey"),
        password: text_of("password"),
    };
    (!connection.server.trim().is_empty()).then_some(connection)
}

/// What to do with what was found: the connection to use, and the tidying up
/// that goes with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    /// The connection the app should connect with.
    pub connection: Connection,
    /// Whether the vault has no usable record and this one has to be written
    /// into it — the migration off a phone whose credentials were only ever in
    /// the plaintext file.
    pub write_vault: bool,
    /// Whether a plaintext file is still there and has to be deleted: once the
    /// vault holds the credential, the copy in the app's directory is a
    /// credential lying around in the open.
    pub clear_file: bool,
}

/// Which credential to use, out of what the vault and the plaintext file hold.
///
/// The vault wins whenever it holds a readable record, and a plaintext file
/// next to it is cleared. A vault that is empty, unreadable or corrupt falls
/// back to the file — and then the record is written into the vault and the
/// file removed. Nothing anywhere means nothing: the app is not configured.
pub fn resolve(vault: Option<&str>, legacy: Option<Connection>) -> Option<Resolution> {
    match vault.and_then(decode) {
        Some(connection) => Some(Resolution {
            connection,
            write_vault: false,
            clear_file: legacy.is_some(),
        }),
        None => legacy.map(|connection| Resolution {
            connection,
            write_vault: true,
            clear_file: true,
        }),
    }
}

/// Why a save did not happen.
#[derive(Debug)]
pub enum StoreError {
    /// The directory could not be made or written to.
    Io(std::io::Error),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "could not write the settings file: {error}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// The fallback store: `connection.json` in the directory the app was given.
#[derive(Debug, Clone)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    /// A store whose file is `connection.json` in `dir`.
    pub fn new(dir: impl AsRef<Path>) -> Self {
        Self {
            path: dir.as_ref().join(FILE_NAME),
        }
    }

    /// Where the file is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The saved connection, or `None` when there is none to read.
    pub fn load(&self) -> Option<Connection> {
        decode(&std::fs::read_to_string(&self.path).ok()?)
    }

    /// Writes `connection`, readable only by this user.
    pub fn save(&self, connection: &Connection) -> Result<(), StoreError> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(StoreError::Io)?;
        }
        let text = encode(connection);
        std::fs::write(&self.path, text).map_err(StoreError::Io)?;
        restrict(&self.path).map_err(StoreError::Io)?;
        Ok(())
    }

    /// Forgets the connection: the next start is a first start.
    pub fn clear(&self) -> Result<(), StoreError> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(StoreError::Io(error)),
        }
    }
}

/// Owner read-and-write only, on the platforms that have such a thing.
#[cfg(unix)]
fn restrict(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

/// On platforms without Unix permissions the app's own directory is the
/// boundary.
#[cfg(not(unix))]
fn restrict(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of this test's own, removed when the test's value drops.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("sleeve-store-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn connection() -> Connection {
        Connection {
            server: "http://10.0.0.2:4533".to_owned(),
            user: "admin".to_owned(),
            api_key: "a-key".to_owned(),
            password: String::new(),
        }
    }

    #[test]
    fn a_saved_connection_reads_back_the_same() {
        let dir = TempDir::new("round-trip");
        let store = Store::new(&dir.0);
        assert_eq!(store.load(), None, "nothing saved yet");

        store.save(&connection()).unwrap();
        assert_eq!(store.load(), Some(connection()));
        assert_eq!(store.path().file_name().unwrap(), FILE_NAME);
    }

    #[test]
    fn a_missing_or_broken_file_is_just_not_connected() {
        let dir = TempDir::new("broken");
        let store = Store::new(&dir.0);
        std::fs::write(store.path(), "not json at all").unwrap();
        assert_eq!(store.load(), None);

        std::fs::write(store.path(), "{}").unwrap();
        assert_eq!(store.load(), None);

        std::fs::write(store.path(), r#"{"user":"admin"}"#).unwrap();
        assert_eq!(store.load(), None, "a connection needs a server");
    }

    #[test]
    fn clearing_forgets_the_connection_and_clearing_twice_is_fine() {
        let dir = TempDir::new("clear");
        let store = Store::new(&dir.0);
        store.save(&connection()).unwrap();
        store.clear().unwrap();
        assert_eq!(store.load(), None);
        store.clear().unwrap();
    }

    #[test]
    fn saving_makes_the_directory_if_it_was_not_there() {
        let dir = TempDir::new("mkdir");
        let store = Store::new(dir.0.join("nested").join("data"));
        store.save(&connection()).unwrap();
        assert!(store.path().exists());
        assert_eq!(store.load(), Some(connection()));
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_readable_only_by_its_owner() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("perms");
        let store = Store::new(&dir.0);
        store.save(&connection()).unwrap();
        let mode = std::fs::metadata(store.path())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    }

    #[test]
    fn a_connection_is_complete_only_with_a_server_a_user_and_a_credential() {
        assert!(connection().is_complete());
        assert!(connection().uses_api_key());

        let mut password_only = connection();
        password_only.api_key.clear();
        password_only.password = "hunter2".to_owned();
        assert!(password_only.is_complete());
        assert!(!password_only.uses_api_key());

        let mut no_credential = connection();
        no_credential.api_key.clear();
        assert!(!no_credential.is_complete());

        let mut no_server = connection();
        no_server.server = "   ".to_owned();
        assert!(!no_server.is_complete());
    }

    #[test]
    fn the_debug_of_a_connection_never_shows_a_credential() {
        let text = format!("{:?}", connection());
        assert!(!text.contains("a-key"), "{text}");
        assert!(text.contains("api_key: \"(set)\""), "{text}");
        assert!(text.contains("password: \"(none)\""), "{text}");
        assert!(
            text.contains("10.0.0.2"),
            "the address is not a secret: {text}"
        );
    }

    #[test]
    fn the_record_is_the_same_bytes_in_a_vault_and_in_a_file() {
        let encoded = encode(&connection());
        assert_eq!(decode(&encoded), Some(connection()));
        // What a build from before the vault wrote: the same keys.
        let old = r#"{
            "server": "http://10.0.0.2:4533",
            "user": "admin",
            "apiKey": "a-key",
            "password": ""
        }"#;
        assert_eq!(decode(old), Some(connection()));
        assert_eq!(decode(""), None);
        assert_eq!(decode("garbage"), None);
        assert_eq!(decode(r#"{"server":"  "}"#), None);
    }

    #[test]
    fn a_vault_holding_a_record_is_used_and_the_plaintext_file_goes() {
        let vault = encode(&connection());
        let resolution = resolve(Some(&vault), Some(connection())).expect("a connection");
        assert_eq!(resolution.connection, connection());
        assert!(!resolution.write_vault, "the vault already holds it");
        assert!(resolution.clear_file, "a leftover file is deleted");

        // Nothing else on disk: nothing to clear.
        let only_vault = resolve(Some(&vault), None).expect("a connection");
        assert!(!only_vault.clear_file);
    }

    #[test]
    fn a_phone_connected_before_the_vault_has_its_record_migrated() {
        let resolution = resolve(None, Some(connection())).expect("a connection");
        assert_eq!(resolution.connection, connection());
        assert!(
            resolution.write_vault,
            "the file's record moves into the vault"
        );
        assert!(resolution.clear_file, "and the plaintext file is deleted");
    }

    #[test]
    fn an_empty_or_corrupt_vault_falls_back_to_the_file_and_then_to_nothing() {
        // Empty vault, no file: not connected.
        assert_eq!(resolve(None, None), None);
        // A vault whose bytes do not read as a connection is no record at all.
        assert_eq!(resolve(Some("not-a-record"), None), None);
        // With a file beside it, the file is used and re-written to the vault.
        let recovered = resolve(Some("not-a-record"), Some(connection())).expect("a connection");
        assert!(recovered.write_vault);
        assert!(recovered.clear_file);
    }
}
