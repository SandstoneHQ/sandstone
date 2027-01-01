//! Keeps an installed copy up to date. It looks for a new version now and then, fetches it in the background, and
//! puts it in place when the app quits or when asked to. A version only counts with our signature on it, and one
//! that doesn't start gives way to the old one. Copies that weren't installed, like `cargo run`, are left alone.

use std::path::PathBuf;
use std::sync::Arc;

use rune::{Tx, Waker};
use rune_update::apply::{ApplyHostConfig, run_if_asked_with};
use rune_update::config::UpdaterConfig;
use rune_update::engine::UpdateEngine;
use rune_update::feed::StaticJsonFeed;
use rune_update::hooks::DefaultHooks;
use rune_update::machine::View;
use rune_update::platform::Platform;
use rune_update::service::{Answer, Ticket, UpdaterService};
use rune_update::store::{FileUpdateStore, UpdateStore};
use rune_update::transport::UreqTransport;
use rune_update::trust::{SignatureMode, TrustPolicy};

use crate::app::App;
use crate::store::home;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ID: &str = "com.usesandstone.Sandstone";
const PLACE: &str = "https://usesandstone.com/releases/latest.json";
/// The public half of the key that signs versions. The other half is only on the computer they are released from.
const KEY: [u8; 32] = *include_bytes!("../assets/update.key");

/// Built by the person who uses it, with bin/mac. Our next version would take away what they changed.
pub const OWN: bool = option_env!("SANDSTONE_OWN").is_some();

pub struct Updates {
    service: UpdaterService,
    /// The version that is fetched and waiting.
    pub ready: Option<String>,
    asked: Option<Ticket>,
    trouble: Option<String>,
    back: Back,
}

/// Says that a new version waits, when somebody comes back to the window, and not more than once a day.
#[derive(Default)]
struct Back {
    away: bool,
    told: i64,
}

impl Back {
    fn tells(&mut self, ready: bool, here: bool, now: i64) -> bool {
        let back = std::mem::replace(&mut self.away, !here) && here;
        let yes = ready && back && now - self.told >= 86_400;
        if yes { self.told = now }
        yes
    }
}

fn folder() -> PathBuf {
    if cfg!(target_os = "macos") {
        return home().join("Library/Caches").join(ID).join("Updates");
    }
    if cfg!(windows) { return crate::store::local().join("Sandstone").join("Updates") }
    std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".cache")).join("sandstone/updates")
}

fn config() -> UpdaterConfig {
    let mut c = UpdaterConfig::new("Sandstone", VERSION);
    c.bundle_id = ID.into();
    c.install_on_quit = true;
    if std::env::var_os("SANDSTONE_RELEASES").is_some() {
        c.initial_delay = std::time::Duration::from_secs(1);
    }
    c.updates_dir = Some(folder());
    c.trust = TrustPolicy {
        ed25519_public_keys: vec![KEY],
        signature_mode: SignatureMode::Required,
        enforce_monotonic_sequence: true,
        ..TrustPolicy::default()
    };
    c
}

/// Where new versions are. Tests look somewhere else, and still need the signature.
fn place() -> String {
    std::env::var("SANDSTONE_RELEASES").unwrap_or_else(|_| PLACE.into())
}

fn platform() -> Option<Arc<dyn Platform>> {
    let config = config();
    let exe = std::env::current_exe().ok()?;
    let store: Arc<dyn UpdateStore> = Arc::new(FileUpdateStore::new(folder().join("store.json")));
    let feed = Arc::new(StaticJsonFeed::new(place()).with_expected_identity("sandstone", "desktop", "stable"));
    let engine = Arc::new(UpdateEngine::new(config.clone(), feed, Arc::new(UreqTransport::new()), store));
    let hooks = Arc::new(DefaultHooks);
    #[cfg(target_os = "macos")]
    {
        use rune_update::macos::{MacPlatform, MacUpdateConfig};
        MacPlatform::with_engine(&exe, config, MacUpdateConfig::default(), engine, hooks).map(|p| Arc::new(p) as Arc<dyn Platform>)
    }
    #[cfg(target_os = "linux")]
    {
        use rune_update::linux::Linux;
        Linux::with_engine(&exe, linux(), engine, hooks).map(|p| Arc::new(p) as Arc<dyn Platform>)
    }
    #[cfg(windows)]
    {
        use rune_update::windows::{WindowsOptions, WindowsPlatform};
        // The installer writes this. Without it somebody only unpacked the program or built it, and it is left alone.
        if !exe.with_file_name(rune_update::win_install::RECEIPT).is_file() { return None }
        let options = WindowsOptions { product: Some(product()), ..WindowsOptions::default() };
        WindowsPlatform::with_engine(&exe, engine, Some(hooks), options).map(|p| p as Arc<dyn Platform>)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (exe, engine, hooks);
        None
    }
}

#[cfg(target_os = "linux")]
fn linux() -> rune_update::linux::LinuxUpdateConfig {
    let mut c = rune_update::linux::LinuxUpdateConfig::from_updater(&config());
    c.extra_share_files = vec!["licences/LICENSE".into(), "licences/licences.txt".into()];
    c
}

/// What Windows knows it by: in the Start menu, in the list of apps, and when it is removed. Taking it off the computer
/// never takes the notes with it.
#[cfg(windows)]
fn product() -> rune_update::win_install::ProductSpec {
    rune_update::win_install::ProductSpec::new("Sandstone", ID, "sandstone.exe", VERSION)
        .with_app_artifact("sandstone", "desktop")
        .with_scheme("")
        .with_publisher("UpTech doo")
        .with_homepage("https://usesandstone.com")
        .with_protected_data_dirs(vec![crate::store::local().join("Sandstone")])
}

/// Whoever put it in the menu of Linux, or a new version in place, wrote that it is for developers. It is for everybody,
/// and has a quick note. Nothing when it says so already, or when somebody wrote this entry themselves.
pub fn entry(text: &str) -> Option<String> {
    if !text.lines().any(|l| l.trim() == "X-Rune-Managed=true") || text.contains("[Desktop Action quick]") { return None }
    let exec = text.lines().find_map(|l| l.strip_prefix("Exec="))?.trim_end().trim_end_matches("%U").trim_end().to_owned();
    let mut out = String::new();
    for l in text.lines() {
        out.push_str(if l.starts_with("Categories=") { "Categories=Office;\nComment=Notes, boards, calendars, tasks and whiteboards\nActions=quick;" } else { l });
        out.push('\n');
    }
    Some(format!("{out}\n[Desktop Action quick]\nName=Quick note\nExec={exec} --quick\n"))
}

/// Puts that right in the menu of this person.
#[cfg(target_os = "linux")]
pub fn in_menu() {
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".local/share"));
    let file = data.join("applications").join(format!("{ID}.desktop"));
    if std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) && let Ok(was) = std::fs::read_to_string(&file) && let Some(new) = entry(&was) {
        // Beside it first, so that the menu never reads half of it.
        let part = file.with_extension(format!("{}.new", std::process::id()));
        if std::fs::write(&part, new).and_then(|()| std::fs::rename(&part, &file)).is_err() { let _ = std::fs::remove_file(&part); }
    }
}

/// The same program puts a new version in place, started by the old one with its own arguments. On Windows it also is
/// its own installer. This never returns then.
pub fn finish_if_asked() {
    let host = ApplyHostConfig::new(|| Some(folder()));
    #[cfg(target_os = "linux")]
    let host = host.with_linux(linux);
    #[cfg(windows)]
    let host = host.with_windows(|| rune_update::windows::supervisor::SupervisorConfig { product: Some(product()), ..Default::default() });
    run_if_asked_with(host);
}

impl Updates {
    pub fn start(waker: Waker) -> Updates {
        let store = Arc::new(FileUpdateStore::new(folder().join("store.json")));
        let service = UpdaterService::start(&config(), Box::new(platform), Some(store), None, None, Some(waker));
        Updates { service, ready: None, asked: None, trouble: None, back: Back::default() }
    }

    pub fn quitting(&mut self) {
        self.service.quitting();
        self.service.finish_quit();
    }
}

/// Looks for a new version now, and says what it found.
pub fn look(s: &mut App, tx: &mut Tx) {
    match &mut s.updates {
        Some(u) if u.ready.is_some() => restart(s, tx),
        Some(u) if u.asked.is_none() && u.service.snapshot().state != View::Disabled => {
            u.asked = Some(u.service.check());
            s.say("Checking for updates", None, tx);
        }
        Some(u) if u.asked.is_some() => {}
        _ => s.say(format!("Sandstone {VERSION}. This copy doesn't update itself"), None, tx),
    }
}

pub fn restart(s: &mut App, tx: &mut Tx) {
    s.save_now();
    if let Some(u) = &mut s.updates {
        u.service.install();
    }
    poll(s, tx);
}

/// Hears from the background. Returns whether something on screen changed.
pub fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let Some(u) = &mut s.updates else { return false };
    u.service.poll();
    // Notes are saved as they are written, so there is never a reason to say no.
    while let Some(attempt) = u.service.pending_quit_consent() {
        u.service.approve_quit(attempt);
        u.service.poll();
    }
    if u.service.take_handoff_quit() {
        if u.service.relaunches() { tx.relaunch() } else { tx.quit() }
    }
    let ready = match &u.service.snapshot().state {
        View::Ready(v) | View::Installing(v) => Some(v.clone()),
        _ => None,
    };
    let changed = ready != u.ready;
    u.ready = ready;
    // Not shown unless somebody asked: it tries again by itself.
    if let View::Error(e) = &u.service.snapshot().state
        && u.trouble.as_ref() != Some(e)
    {
        eprintln!("sandstone: no update this time: {e}");
        u.trouble = Some(e.clone());
    }
    let words = match u.asked.and_then(|t| u.service.take_answer(t)) {
        Some(Answer::Checked(View::Error(_))) => "Could not look for updates. Try again later".into(),
        Some(Answer::Checked(View::UpToDate | View::Idle)) => format!("Sandstone {VERSION} is the newest"),
        Some(_) => match &u.ready {
            Some(v) => format!("Sandstone {v} is ready"),
            None => format!("Sandstone {VERSION} is the newest"),
        },
        None => {
            let free = s.over.is_none() && s.menu.is_none() && s.toast.is_none();
            if !u.back.tells(u.ready.is_some() && free, s.focused.get(), crate::when::now()) { return changed }
            let words = format!("Sandstone {} is ready", u.ready.as_deref().unwrap_or_default());
            s.say_for(words, Some(crate::library::Undo::Restart), 20.0, tx);
            return true;
        }
    };
    u.asked = None;
    s.say(words, None, tx);
    true
}

#[cfg(test)]
mod tests {
    use super::Back;

    #[test]
    fn it_says_so_when_somebody_comes_back() {
        let mut b = Back::default();
        let at = 2_000_000;
        assert!(!b.tells(true, true, at), "not in the middle of writing");
        assert!(!b.tells(true, false, at + 10));
        assert!(b.tells(true, true, at + 20));
        assert!(!b.tells(true, true, at + 30));
        // Once a day is enough.
        assert!(!b.tells(true, false, at + 40) && !b.tells(true, true, at + 50));
        assert!(!b.tells(true, false, at + 90_000) && b.tells(true, true, at + 90_010));
        // Nothing waits.
        assert!(!b.tells(false, false, at + 200_000) && !b.tells(false, true, at + 200_010));
    }
}
