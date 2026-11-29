//! The update token an older build kept, deleted once at start (D18, P5-R7).
//!
//! Builds before P5 read private releases with a GitHub token the user pasted in About, kept in
//! the OS store (the macOS keychain, the Windows Credential Manager or the Secret Service: service
//! [`KEYRING_SERVICE`], user [`KEYRING_USER`]) or, on a Linux with no Secret Service, in the `0600`
//! file [`TOKEN_FILE`] in the app data folder. Updates now read the public repository with no
//! token, so a release build deletes both forms once, at its first start, and writes
//! [`FORGOTTEN_MARKER`] so it never asks the OS store again: on macOS each ad hoc signed build is a
//! new app to the keychain, which may ask the user's leave for the delete, and that must not come
//! back at every start. An error is logged and never stops the start.
//!
//! `keyring` stays a dependency for this one delete only: the crate that wrote the entry finds it
//! by the same service and user on each OS. It goes with this module, once no installed build
//! older than P5 is left.

use std::fs;
use std::io;
use std::path::Path;

/// The OS store's service name an older build kept the token under.
pub const KEYRING_SERVICE: &str = "jarvis";

/// The OS store's user name an older build kept the token under.
pub const KEYRING_USER: &str = "update-token";

/// The file form, in the app data folder.
pub const TOKEN_FILE: &str = "update-token";

/// The file form's temp file, left by a write that stopped half way.
pub const TOKEN_TMP: &str = ".update-token.tmp";

/// Written in the app data folder once the delete ran: no later start runs it again.
pub const FORGOTTEN_MARKER: &str = ".update-token-forgotten";

/// What one start's delete did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Forgotten {
    /// The delete ran at this start (no marker was there).
    pub ran: bool,
    /// A token file (or its temp file) was there and is gone.
    pub file: bool,
    /// The OS store held an entry and it is gone.
    pub keychain: bool,
}

/// Deletes a kept token once: the file form in `app_data_dir`, then the OS store's entry through
/// `delete_entry` (the real one is [`delete_os_entry`]; a test passes its own store's), then
/// writes [`FORGOTTEN_MARKER`]. With the marker there it does nothing. Blocking: an OS store may
/// wait on the user's answer, so call it off the window's and the async runtime's threads.
pub fn forget_once(
    app_data_dir: &Path,
    delete_entry: impl FnOnce() -> keyring::Result<()>,
) -> Forgotten {
    let marker = app_data_dir.join(FORGOTTEN_MARKER);
    if marker.exists() {
        return Forgotten::default();
    }
    let mut file = false;
    for name in [TOKEN_FILE, TOKEN_TMP] {
        match fs::remove_file(app_data_dir.join(name)) {
            Ok(()) => file = true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => log::warn!("the old update token file was not deleted ({error})"),
        }
    }
    let keychain = match delete_entry() {
        Ok(()) => true,
        Err(keyring::Error::NoEntry | keyring::Error::NoDefaultStore) => false,
        Err(error) => {
            log::warn!(
                "the old update token in the system's credential store was not deleted ({error})"
            );
            false
        }
    };
    // Once means once: a store that refused (a locked keyring, a denied prompt) is not asked
    // again at each start. A token left there reads nothing: the user revokes it on GitHub.
    if let Err(error) = fs::create_dir_all(app_data_dir).and_then(|()| fs::write(&marker, b"")) {
        log::warn!("the update token's marker was not written ({error})");
    }
    Forgotten {
        ran: true,
        file,
        keychain,
    }
}

/// Deletes the OS store's entry an older build kept the token in.
///
/// # Errors
///
/// The store's error; [`keyring::Error::NoEntry`] when it holds none,
/// [`keyring::Error::NoDefaultStore`] when the machine has no store.
pub fn delete_os_entry() -> keyring::Result<()> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)?.delete_credential()
}
