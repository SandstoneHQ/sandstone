//! A key goes from one device of somebody to another one of theirs, so that nobody types a long one on a phone.
//!
//! The device that wants it shows a code of twelve signs. Somebody types that on the device that has the key, which locks
//! the key with it. Our server passes the locked key on to whoever is connected, and keeps nothing. It never sees the
//! code. That is 60 bits, stretched by 300,000 rounds, so trying them all is out of reach.
//!
//! Sign-ins don't go this way. A service gives each device its own, and one that is used in two places stops working.

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::rand::SecureRandom;
use rune::Tx;
use rune_json::{Value, json};

use super::{feed, keys, window};
use crate::app::App;
use crate::library::Undo;

/// Without I, L, O and U, which are read as something else. 32 of them, so a random byte is no more often one than another.
const LETTERS: &[u8; 32] = b"ABCDEFGHJKMNPQRSTVWXYZ0123456789";
pub const LONG: usize = 12;
const ROUNDS: u32 = 300_000;
/// Seconds until there is another code.
const LASTS: f64 = 600.0;
/// Seconds between two times it asks, for a device that is opened later.
const AGAIN: f64 = 4.0;
/// What fits into one message, locked and written in letters.
const MOST: usize = 3500;

/// This device wants keys.
pub struct Wait {
    id: String,
    pub code: String,
    /// Which. With none, all that the other device has.
    pub names: Vec<String>,
    until: f64,
    next: f64,
}

/// Another device wants keys.
pub struct Asked {
    id: String,
    pub device: String,
    pub names: Vec<String>,
    until: f64,
}

struct Sent {
    id: String,
    device: String,
    proof: String,
    until: f64,
}

#[derive(Default)]
pub struct Hand {
    pub wait: Option<Wait>,
    pub asked: Option<Asked>,
    sent: Option<Sent>,
    /// The one that was already talked about.
    told: String,
    /// Until when that is asked. Another message takes its place only for as long as that one shows.
    asks: f64,
}

impl Hand {
    /// Somebody pressed Send it, so it isn't asked again.
    pub fn answered(&mut self) {
        self.asks = 0.0;
    }
}

/// What a thread of this has done.
#[derive(Debug)]
pub enum Done {
    /// This device has at least one of the keys that this one asks for.
    Has(String),
    Locked { id: String, body: String, proof: String },
    No(String),
    /// These are here now.
    Here { id: String, names: Vec<String>, proof: String },
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    ring::rand::SystemRandom::new().fill(&mut b).expect("the system gives random numbers");
    b
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() { return None }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn new_code() -> String {
    random::<LONG>().iter().map(|b| LETTERS[usize::from(b & 31)] as char).collect()
}

/// As it is shown: "K7QF 92MX ABCD".
pub fn shown(code: &str) -> String {
    code.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join(" ")
}

/// What somebody meant when they typed it.
pub fn typed(s: &str) -> String {
    s.to_uppercase().chars().filter(|c| c.is_alphanumeric()).map(|c| match c { 'O' => '0', 'I' | 'L' => '1', c => c }).collect()
}

/// What locks it, and what shows afterwards that it was opened.
fn stretch(code: &str, id: &str, salt: &[u8]) -> (LessSafeKey, String) {
    let mut out = [0; 64];
    let salt = [b"sandstone key\n", id.as_bytes(), b"\n", salt].concat();
    ring::pbkdf2::derive(ring::pbkdf2::PBKDF2_HMAC_SHA256, std::num::NonZeroU32::new(ROUNDS).expect("not 0"), &salt, code.as_bytes(), &mut out);
    (LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &out[..32]).expect("32 bytes")), hex(&out[32..]))
}

/// Each salt makes another key, which locks one thing, so the number that is never used twice can stay the same.
fn once() -> Nonce {
    Nonce::assume_unique_for_key([0; 12])
}

/// The words locked with the code, and the proof that somebody could open them.
pub fn lock(code: &str, id: &str, words: &str) -> (String, String) {
    let salt = random::<16>();
    let (key, proof) = stretch(code, id, &salt);
    let mut b = words.as_bytes().to_vec();
    key.seal_in_place_append_tag(once(), Aad::from(id.as_bytes()), &mut b).expect("it is short");
    (format!("{}.{}", hex(&salt), hex(&b)), proof)
}

pub fn unlock(code: &str, id: &str, locked: &str) -> Option<(String, String)> {
    let (salt, b) = locked.split_once('.')?;
    let (key, proof) = stretch(code, id, &unhex(salt)?);
    let mut b = unhex(b)?;
    let words = key.open_in_place(once(), Aad::from(id.as_bytes()), &mut b).ok()?;
    Some((String::from_utf8(words.to_vec()).ok()?, proof))
}

fn send(s: &App, v: &Value) {
    if let Some(l) = &s.sync.line { l.hand(rune_json::to_string(v).unwrap_or_default().into_bytes()) }
}

/// Whether it can be done at all: signed in, on a server.
pub fn can(s: &App) -> bool {
    s.me().is_some() && s.can_sync() && !s.is_client()
}

/// For the pictures: this device waits with a code, or without one another device does.
pub fn pretend(s: &mut App, code: &str) {
    let names = vec!["api.example.com".to_owned()];
    if code.is_empty() {
        s.dash.hand.asked = Some(Asked { id: String::new(), device: "Pixel 10 Pro XL".into(), names, until: f64::MAX });
    } else {
        s.dash.hand.wait = Some(Wait { id: String::new(), code: code.into(), names, until: f64::MAX, next: f64::MAX });
    }
}

/// Shows a code, and asks the other devices.
pub fn begin(s: &mut App, names: Vec<String>) {
    stop(s);
    s.dash.hand.wait = Some(Wait { id: hex(&random::<8>()), code: new_code(), names, until: 0.0, next: 0.0 });
}

fn stop(s: &mut App) {
    if let Some(w) = s.dash.hand.wait.take() { send(s, &json!({ "k": "stop", "id": w.id })) }
}

pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) {
    let h = &mut s.dash.hand;
    if h.asked.as_ref().is_some_and(|a| clock > a.until) { h.asked = None }
    if h.sent.as_ref().is_some_and(|x| clock > x.until) {
        h.sent = None;
        window::not_given(s, "No device opened it. Check that the code is still the same there, and type it again".into());
    }
    if let Some(x) = &s.dash.hand.sent { tx.wake_at(x.until) }
    // Another message was in its place for a moment. Without this one nobody can answer.
    if let Some(a) = s.dash.hand.asked.as_ref().filter(|a| a.id == s.dash.hand.told && s.toast.is_none() && !window::gives(&s.over)) {
        let left = s.dash.hand.asks - clock;
        if left > 1.0 { s.say_for(format!("{} asks for {}", a.device, what(&a.names)), Some(Undo::SendKey), left, tx) }
    }
    let Some(w) = &mut s.dash.hand.wait else { return };
    // Nobody looks at the code any more.
    if !window::waits(&s.over) { return stop(s) }
    if w.until == 0.0 { w.until = clock + LASTS }
    if clock > w.until {
        let names = w.names.clone();
        begin(s, names);
        return tx.wake_at(clock);
    }
    if clock >= w.next {
        w.next = clock + AGAIN;
        let v = json!({ "k": "want", "id": w.id.as_str(), "device": crate::account::this_device(), "names": w.names.clone() });
        send(s, &v);
    }
    if let Some(w) = s.dash.hand.wait.as_ref().filter(|w| w.next < f64::MAX) { tx.wake_at(w.next) }
}

/// Something came from another device of the same person.
pub fn heard(s: &mut App, body: &[u8], clock: f64, tx: &mut Tx) {
    let Some(v) = std::str::from_utf8(body).ok().and_then(|b| rune_json::parse_owned(b).ok()) else { return };
    let word = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let id = word("id");
    match word("k").as_str() {
        "want" if id.len() == 16 => {
            let names: Vec<String> = v.get("names").and_then(Value::as_array).unwrap_or_default().iter().filter_map(|n| n.as_str().map(|n| n.chars().take(200).collect())).take(20).collect();
            let device: String = word("device").chars().filter(|c| !c.is_control()).take(40).collect();
            s.dash.hand.asked = Some(Asked { id: id.clone(), device: if device.is_empty() { "Your other device".into() } else { device }, names: names.clone(), until: clock + 3.0 * AGAIN });
            tx.wake_at(clock + 3.0 * AGAIN + 0.1);
            if s.dash.hand.told != id {
                feed::work(s, move |tell| if has(&names).is_ok_and(|n| !n.is_empty()) { tell(feed::News::Hand(Done::Has(id))) });
            }
        }
        "stop" => if s.dash.hand.asked.as_ref().is_some_and(|a| a.id == id) { s.dash.hand.asked = None },
        "key" => {
            let Some(w) = s.dash.hand.wait.as_ref().filter(|w| w.id == id) else { return };
            let (code, names, locked) = (w.code.clone(), w.names.clone(), word("box"));
            feed::work(s, move |tell| {
                // With another code it is as if nothing came. The other device says that nobody opened it.
                let Some((words, proof)) = unlock(&code, &id, &locked) else { return };
                match put(&words, &names) {
                    Ok(names) => tell(feed::News::Hand(Done::Here { id, names, proof })),
                    Err(e) => tell(feed::News::Hand(Done::No(e))),
                }
            });
        }
        "got" => if s.dash.hand.sent.as_ref().is_some_and(|x| x.id == id && x.proof == word("proof")) {
            let device = s.dash.hand.sent.take().map(|x| x.device).unwrap_or_default();
            s.dash.hand.asked = None;
            window::given(s, tx);
            s.say(format!("{device} has the key now"), None, tx);
        },
        _ => {}
    }
}

/// Which of these are on this device. Never sign-ins.
fn has(names: &[String]) -> Result<Vec<String>, String> {
    Ok(keys::list()?.into_iter().filter(|n| !n.starts_with("mcp ") && (names.is_empty() || names.contains(n))).collect())
}

fn put(words: &str, names: &[String]) -> Result<Vec<String>, String> {
    let v = rune_json::parse_owned(words).map_err(|e| e.to_string())?;
    let here = keys::list()?;
    let mut out = Vec::new();
    for (n, k) in v.as_object().unwrap_or_default() {
        // Only what was asked for. When that is everything, what is here already stays.
        let wanted = if names.is_empty() { !here.contains(n) } else { names.contains(n) };
        if let Some(k) = k.as_str().filter(|k| wanted && !k.is_empty() && !n.starts_with("mcp ")) {
            keys::write(n, k)?;
            out.push(n.clone());
        }
    }
    Ok(out)
}

/// Locks what the other device wants with the code somebody typed. Says what is wrong with that.
pub fn give(s: &mut App, code: &str) -> Result<(), String> {
    let code = typed(code);
    let Some(a) = &s.dash.hand.asked else { return Err("No other device asks for a key any more".into()) };
    if code.len() != LONG { return Err(format!("The code has {LONG} letters and numbers")) }
    let (id, names) = (a.id.clone(), a.names.clone());
    feed::work(s, move |tell| {
        let how = has(&names).and_then(|have| {
            if have.is_empty() { return Err("The key isn\u{2019}t on this device".into()) }
            let mut all = Vec::new();
            for n in have { if let Some(k) = keys::read(&n)? { all.push((n, Value::from(k))) } }
            let words = rune_json::to_string(&Value::Object(all.into_iter().collect())).map_err(|e| e.to_string())?;
            if words.len() > MOST { return Err("That is too much at once. Ask for one key at a time there".into()) }
            Ok(lock(&code, &id, &words))
        });
        tell(feed::News::Hand(match how { Ok((body, proof)) => Done::Locked { id, body, proof }, Err(e) => Done::No(e) }));
    });
    Ok(())
}

pub fn done(s: &mut App, d: Done, tx: &mut Tx) {
    match d {
        Done::Has(id) => {
            let Some(a) = s.dash.hand.asked.as_ref().filter(|a| a.id == id && s.dash.hand.told != id) else { return };
            let words = format!("{} asks for {}", a.device, what(&a.names));
            s.dash.hand.told = id;
            s.dash.hand.asks = tx.clock() + 30.0;
            if !window::gives(&s.over) { s.say_for(words, Some(Undo::SendKey), 30.0, tx) }
        }
        Done::Locked { id, body, proof } => {
            let device = s.dash.hand.asked.as_ref().map(|a| a.device.clone()).unwrap_or_default();
            send(s, &json!({ "k": "key", "id": id.as_str(), "box": body }));
            let until = tx.clock() + 12.0;
            s.dash.hand.sent = Some(Sent { id, device, proof, until });
            tx.wake_at(until + 0.1);
        }
        Done::No(e) => window::not_given(s, e),
        Done::Here { id, names, proof } => {
            if s.dash.hand.wait.as_ref().is_none_or(|w| w.id != id) { return }
            send(s, &json!({ "k": "got", "id": id, "proof": proof }));
            let one = s.dash.hand.wait.take().is_some_and(|w| !w.names.is_empty());
            window::came(s, one, &names, tx);
        }
    }
}

/// "the key for api.example.com" or "your keys".
pub fn what(names: &[String]) -> String {
    match names {
        [n] => match n.split_once('/') {
            // A plugin has its own.
            Some((h, a)) => format!("the key for {h}, {a}"),
            None => format!("the key for {n}"),
        },
        _ => "your keys".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_code_opens_it() {
        let code = new_code();
        assert!(code.len() == LONG && code.bytes().all(|b| LETTERS.contains(&b)) && code != new_code());
        let (b, proof) = lock(&code, "0011223344556677", "{\"api.example.com\":\"right-key\"}");
        assert!(!b.contains("right"));
        assert_eq!(unlock(&code, "0011223344556677", &b), Some(("{\"api.example.com\":\"right-key\"}".into(), proof)));
        // One letter off, for another time, or changed on the way.
        let other = if code.starts_with('A') { format!("B{}", &code[1..]) } else { format!("A{}", &code[1..]) };
        assert!(unlock(&other, "0011223344556677", &b).is_none());
        assert!(unlock(&code, "0011223344556678", &b).is_none());
        let last = if b.ends_with('0') { '1' } else { '0' };
        assert!(unlock(&code, "0011223344556677", &format!("{}{last}", &b[..b.len() - 1])).is_none());
        for x in ["", ".", "zz.zz", "00", "00.0", "\u{e9}\u{e9}.00"] { assert!(unlock(&code, "0011223344556677", x).is_none()) }
        // Each time it looks different.
        assert_ne!(lock(&code, "1", "x").0, lock(&code, "1", "x").0);
    }

    #[test]
    fn a_code_is_read_as_people_type_it() {
        assert_eq!(shown("K7QF92MXAB01"), "K7QF 92MX AB01");
        assert_eq!(typed(" k7qf-92mx abol"), "K7QF92MXAB01");
        assert_eq!(what(&["api.example.com".into()]), "the key for api.example.com");
        assert_eq!(what(&[]), "your keys");
    }
}
