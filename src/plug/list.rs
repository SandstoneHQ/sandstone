//! The list of plugins that other people made and we looked at, and of those that turned out to be bad. It is one file
//! on our site with our signature on it, so nobody on the way can add to it. Nobody hears which plugins somebody has:
//! the whole list is fetched, and only while the page of apps is open or once a day when there is one from the list.

use rune::Tx;
use rune_json::Value;

use super::about::About;
use super::{From, News, Plug, window};
use crate::app::App;
use crate::apps::Page;
use crate::dash::web::{self, Call, Stop};
use crate::store::Write;
use crate::when;

const PLACE: &str = "https://usesandstone.com/releases/plugins.json";
/// The public half of the key that signs versions of Sandstone signs this too.
const KEY: [u8; 32] = *include_bytes!("../../assets/update.key");
/// Seconds between two looks.
pub const LOOKS: i64 = 86_400;
const MOST: usize = 2000;

/// One plugin on the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub about: About,
    pub url: String,
    /// Of the file we looked at. Another one from the same address is not it.
    pub sha: String,
}

/// One that we took off, and why. With a version, only that one and those before it.
#[derive(Clone, Debug, PartialEq)]
pub struct Bad {
    pub id: String,
    pub until: Option<[u32; 3]>,
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub seq: i64,
    pub all: Vec<Line>,
    pub bad: Vec<Bad>,
    /// As it came, to be kept.
    pub text: String,
}

#[derive(Default)]
pub struct Known {
    list: List,
    looked: i64,
    busy: bool,
    /// The one whose file is on its way.
    pub getting: Option<String>,
    pub trouble: Option<String>,
    /// Another place and another key, for the tests.
    pub place: Option<(String, [u8; 32])>,
}

impl List {
    /// What is in a file that says it is the list, if the signature on it is ours.
    pub fn open(file: &str, key: &[u8; 32]) -> Result<List, String> {
        const NOT: &str = "The list of plugins isn\u{2019}t signed by us.";
        let v = rune_json::parse_owned(file).map_err(|_| "The list of plugins can\u{2019}t be read.")?;
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default();
        let sig: Option<Vec<u8>> = s("sig").as_bytes().chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect();
        // The words in front keep a signature under something else of ours from counting here.
        let signed = format!("sandstone plugins\n{}", s("list"));
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key).verify(signed.as_bytes(), &sig.ok_or(NOT)?).map_err(|_| NOT)?;
        List::read(s("list"), file).ok_or_else(|| "The list of plugins can\u{2019}t be read.".into())
    }

    fn read(s: &str, file: &str) -> Option<List> {
        let v = rune_json::parse_owned(s).ok()?;
        let word = |v: &Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
        let all = v.get("plugins")?.as_array()?.iter().take(MOST).filter_map(|p| {
            let about = About::read(&rune_json::to_string(p.get("about")?).ok()?).ok()?;
            let (url, sha) = (word(p, "url"), word(p, "sha256").to_ascii_lowercase());
            (url.starts_with("https://") && sha.len() == 64 && !about.id.ends_with(".sandstone")).then_some(Line { about, url, sha })
        }).collect();
        let bad = v.get("bad").and_then(|b| b.as_array()).unwrap_or_default().iter().map(|b| Bad { id: word(b, "id"), until: super::about::version(&word(b, "until")), why: word(b, "why") }).collect();
        Some(List { seq: v.get("seq")?.as_i64()?, all, bad, text: file.to_owned() })
    }
}

/// The file that goes online, for a list and the secret half of the key. Only the computer that releases has that.
pub fn sign(list: &str, seed: &[u8]) -> Result<String, String> {
    let key = ring::signature::Ed25519KeyPair::from_seed_unchecked(seed).map_err(|_| "That isn\u{2019}t a key.")?;
    let sig: String = key.sign(format!("sandstone plugins\n{list}").as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect();
    Ok(rune_json::to_string(&rune_json::json!({ "list": list, "sig": sig })).unwrap_or_default())
}

pub fn sha(b: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, b).as_ref().iter().map(|x| format!("{x:02x}")).collect()
}

impl Known {
    /// As it was kept on this device, where it was only put after the signature was looked at.
    pub fn read(kept: Option<String>) -> Known {
        let kept = kept.unwrap_or_default();
        let (at, file) = kept.split_once('\n').unwrap_or(("0", ""));
        let inner = rune_json::parse_owned(file).ok().and_then(|v| v.get("list").and_then(|l| l.as_str()).map(str::to_owned));
        Known { list: inner.and_then(|l| List::read(&l, file)).unwrap_or_default(), looked: at.parse().unwrap_or(0), ..Known::default() }
    }

    pub fn all(&self) -> &[Line] {
        &self.list.all
    }

    pub fn get(&self, id: &str) -> Option<&Line> {
        self.list.all.iter().find(|l| l.about.id == id)
    }

    /// There is a later version of one that came from the list.
    pub fn newer(&self, p: &Plug) -> bool {
        p.from == From::Checked && self.get(&p.about.id).is_some_and(|l| l.about.version > p.about.version)
    }

    pub fn is_bad(&self, a: &About) -> bool {
        self.why_bad(a).is_some()
    }

    pub fn why_bad(&self, a: &About) -> Option<&str> {
        self.list.bad.iter().find(|b| b.id == a.id && b.until.is_none_or(|u| a.version <= u)).map(|b| b.why.as_str())
    }

    pub fn is_file(&self, id: &str, file: &[u8]) -> bool {
        self.get(id).is_some_and(|l| l.sha == sha(file))
    }
}

/// Asks from a thread, and says how it went.
fn ask(s: &App, f: impl FnOnce(bool) -> News + Send + 'static) {
    let (tell, wake, near) = (s.plugs.news.0.clone(), s.saver.waker(), s.plugs.near);
    let _ = std::thread::Builder::new().name("plugins".into()).spawn(move || {
        let _ = tell.send(f(near));
        if let Some(w) = wake { w() }
    });
}

fn get(url: String, near: bool, most: u64) -> Result<Vec<u8>, String> {
    let bad = |e: Stop| match e { Stop::Wrong(w) => w, _ => "It can\u{2019}t be reached. Try again later.".into() };
    let mut r = web::send(&Call { url, ..Call::default() }, near, 5).map_err(bad)?;
    if !r.status().is_success() { return Err(if r.status().as_u16() == 404 { "404".into() } else { "It can\u{2019}t be reached. Try again later.".into() }) }
    r.body_mut().with_config().limit(most).read_to_vec().map_err(|_| "The download was incomplete. Try again.".into())
}

pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) {
    if s.plugs.list.busy || !s.installed && s.plugs.list.place.is_none() { return }
    let has = s.plugs.all.iter().any(|p| p.from != From::Us);
    if !has && s.apps.page != Page::Apps { return }
    let next = s.plugs.list.looked + LOOKS;
    let now = when::now();
    if now < next { return tx.wake_at(clock + (next - now) as f64) }
    (s.plugs.list.busy, s.plugs.list.looked) = (true, now);
    let (url, key) = s.plugs.list.place.clone().unwrap_or_else(|| (PLACE.into(), KEY));
    ask(s, move |near| News::List(get(url, near, 4 << 20).and_then(|b| List::open(&String::from_utf8_lossy(&b), &key))));
}

pub fn came(s: &mut App, l: Result<List, String>, tx: &mut Tx) {
    s.plugs.list.busy = false;
    let list = match l {
        // An old list that somebody put in the place of the new one could hide what is bad.
        Ok(l) if l.seq < s.plugs.list.list.seq => return s.plugs.list.trouble = Some("The list of plugins is older than the one before.".into()),
        Ok(l) => l,
        // Before there is a first list, there is nothing to say about it.
        Err(e) if e == "404" && s.plugs.list.list.seq == 0 => return s.plugs.list.trouble = None,
        Err(e) => return s.plugs.list.trouble = Some(if e == "404" { "It can\u{2019}t be reached. Try again later.".into() } else { e }),
    };
    s.plugs.list.trouble = None;
    s.saver.write(Write::Setting("plugins-list", format!("{}\n{}", s.plugs.list.looked, list.text)));
    s.plugs.list.list = list;
    stop_bad(s, tx);
}

/// Those that turned out to be bad do nothing from now on. What they saved and the notes stay.
fn stop_bad(s: &mut App, tx: &mut Tx) {
    let bad: Vec<(String, String, String)> = s.plugs.all.iter().filter(|p| p.stop.as_deref().is_none_or(|w| !w.starts_with(OFF))).filter_map(|p| s.plugs.list.why_bad(&p.about).map(|w| (p.about.id.clone(), p.about.name.clone(), w.to_owned()))).collect();
    for (id, name, why) in bad {
        super::end(s, &id, format!("{OFF} {why}"));
        s.say_for(format!("{name} was stopped. {OFF} {why}"), None, 20.0, tx);
    }
}

pub const OFF: &str = "We found something bad in it and took it off the list.";

/// Gets the file of one on the list, and offers it when it is the one we looked at.
pub fn fetch(s: &mut App, id: &str, tx: &mut Tx) {
    if s.plugs.list.getting.is_some() { return }
    let Some(l) = s.plugs.list.get(id).cloned() else { return s.say("That plugin isn\u{2019}t on the list any more", None, tx) };
    s.plugs.list.getting = Some(id.to_owned());
    ask(s, move |near| News::File(get(l.url.clone(), near, super::cell::LARGEST as u64).and_then(|b| {
        if sha(&b) == l.sha { Ok((b, l)) } else { Err("The file isn\u{2019}t the one we looked at, so it wasn\u{2019}t added.".into()) }
    })));
}

pub fn file_came(s: &mut App, f: Result<(Vec<u8>, Line), String>, tx: &mut Tx) {
    s.plugs.list.getting = None;
    let r = f.and_then(|(b, l)| {
        let a = super::look(s, &b)?;
        if let Some(why) = s.plugs.list.why_bad(&a) { return Err(format!("We took {} off the list. {why}", a.name)) }
        if a.id != l.about.id { return Err("The file isn\u{2019}t the one we looked at, so it wasn\u{2019}t added.".into()) }
        Ok((a, b))
    });
    match r {
        Ok((a, b)) => window::offer(s, a, b.into(), From::Checked, None, tx),
        Err(e) => s.say_for(if e == "404" { "Its file isn\u{2019}t there any more".into() } else { e }, None, 10.0, tx),
    }
}
