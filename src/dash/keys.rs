//! Keys and sign-ins for services. They are in the secure storage of this device: the Keychain, the Keystore of a phone
//! the Credential Manager of Windows or the keyring of the desktop. They are in no note and never go to our server in a way it could read.
//!
//! All of this waits for the system, so it is only called away from the window.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::credentials::Credentials;

const SERVICE: &str = "com.usesandstone.sandstone.services";
/// Which there are, because a store can't be asked for a list.
const LIST: &str = "all";

/// Only an app with a window on a device opens its secure storage. A test that forgets about that writes to memory.
static REAL: AtomicBool = AtomicBool::new(false);

pub fn on_this_device() {
    REAL.store(true, Ordering::Relaxed);
}

fn store() -> Credentials {
    static ELSE: OnceLock<Credentials> = OnceLock::new();
    if REAL.load(Ordering::Relaxed) { Credentials::system() } else { ELSE.get_or_init(Credentials::memory).clone() }
}

/// The name of a key: the service, and whose it is when somebody has more than one there.
pub fn name(host: &str, account: &str) -> String {
    if account.is_empty() { host.to_lowercase() } else { format!("{}/{account}", host.to_lowercase()) }
}

fn trouble<T>(_: T) -> String {
    "The secure storage of this device can\u{2019}t be opened. On Linux it needs a keyring such as GNOME Keyring or KWallet.".into()
}

pub fn read(name: &str) -> Result<Option<String>, String> {
    Ok(store().read_account(SERVICE, name).map_err(trouble)?.and_then(|c| String::from_utf8(c.secret().to_vec()).ok()))
}

pub fn write(name: &str, secret: &str) -> Result<(), String> {
    store().write_account(SERVICE, name, secret.as_bytes()).map_err(trouble)?;
    let mut all = list()?;
    if !all.iter().any(|n| n == name) {
        all.push(name.to_owned());
        all.sort();
        store().write_account(SERVICE, LIST, all.join("\n").as_bytes()).map_err(trouble)?;
    }
    Ok(())
}

pub fn delete(name: &str) -> Result<(), String> {
    store().delete_account(SERVICE, name).map_err(trouble)?;
    let mut all = list()?;
    all.retain(|n| n != name);
    store().write_account(SERVICE, LIST, all.join("\n").as_bytes()).map_err(trouble)
}

pub fn list() -> Result<Vec<String>, String> {
    let c = store().read_account(SERVICE, LIST).map_err(trouble)?;
    Ok(c.and_then(|c| String::from_utf8(c.secret().to_vec()).ok()).unwrap_or_default().lines().filter(|l| !l.is_empty()).map(str::to_owned).collect())
}
