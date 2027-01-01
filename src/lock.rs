//! What makes synced notes readable only for those they are for. See `design/END-TO-END.md`.
//!
//! Everything is sealed with AES-256-GCM. What goes from one person to another is sealed with the pairs of both: X25519 with a
//! pair made for that one box and once more with the pair of whoever sends it, and HKDF with SHA-256. So only the one can open it,
//! and only the other can have sent it. Our server can do neither. All of it is done by aws-lc-rs, which TLS here uses too. This
//! file only says what is put together with what, and none of that may ever change: `the_boxes_of_before_open` has some to keep it so.
//!
//! Whoever seals says what it is about, such as which note and which field. The same words are needed to open it, so our
//! server can't put one box in the place of another.

use std::fmt;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::agreement::{PrivateKey, UnparsedPublicKey, X25519, agree};
use aws_lc_rs::{digest, hkdf, rand};

/// The first byte of every box, so that there can be another kind one day. What was sealed with this one stays as it is then, and opens.
const KIND: u8 = 1;
/// Any byte that a box can begin with, now or later. Nothing readable that is synced begins with one of these.
pub fn is_kind(b: u8) -> bool { (1..16).contains(&b) }
const NONCE: usize = 12;
const TAG: usize = 16;
/// How much longer a box is than what is in it.
pub const MORE: usize = 1 + NONCE + TAG;

/// 32 bytes that nobody sees, also not in a message about something that went wrong.
#[derive(Clone, PartialEq, Eq)]
pub struct Key([u8; 32]);

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("Key") }
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    // Without chance there is no secret, and to go on would be worse than to stop.
    rand::fill(&mut b).expect("the system gives random bytes");
    b
}

struct Long;
impl hkdf::KeyType for Long {
    fn len(&self) -> usize { 32 }
}

fn stretch(salt: &[u8], from: &[u8], what: &str) -> Key {
    let mut out = [0; 32];
    hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(from)
        .expand(&[b"sandstone 1 ", what.as_bytes()], Long).and_then(|k| k.fill(&mut out)).expect("32 bytes are not too many");
    Key(out)
}

impl Key {
    pub fn new() -> Key { Key(random()) }

    pub fn from(b: &[u8]) -> Option<Key> { Some(Key(b.try_into().ok()?)) }

    pub fn bytes(&self) -> &[u8; 32] { &self.0 }

    /// Another key that comes from this one, and from which nobody gets back to it.
    pub fn of(&self, what: &str) -> Key { stretch(&[], &self.0, what) }

    fn cipher(&self) -> LessSafeKey { LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &self.0).expect("the key has 32 bytes")) }

    pub fn seal(&self, about: &str, words: &[u8]) -> Vec<u8> { self.sealed(random(), about, words) }

    /// Always the same box for the same words, so that two devices send the same file. Only for a key that never seals anything else.
    pub fn seal_once(&self, about: &str, words: &[u8]) -> Vec<u8> {
        let k = self.of("once");
        self.sealed(std::array::from_fn(|i| k.0[i]), about, words)
    }

    fn sealed(&self, nonce: [u8; NONCE], about: &str, words: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(words.len() + MORE);
        out.push(KIND);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(words);
        let tag = self.cipher().seal_in_place_separate_tag(Nonce::assume_unique_for_key(nonce), Aad::from(about.as_bytes()), &mut out[1 + NONCE..])
            .expect("nothing here is as long as 64 GB");
        out.extend_from_slice(tag.as_ref());
        out
    }

    /// `None` when it was sealed with another key, is about something else, or isn't whole.
    pub fn open(&self, about: &str, sealed: &[u8]) -> Option<Vec<u8>> {
        if sealed.len() < MORE || sealed[0] != KIND { return None }
        let nonce = Nonce::try_assume_unique_for_key(&sealed[1..=NONCE]).ok()?;
        let mut b = sealed[1 + NONCE..].to_vec();
        let n = self.cipher().open_in_place(nonce, Aad::from(about.as_bytes()), &mut b).ok()?.len();
        b.truncate(n);
        Some(b)
    }

    /// Another key in a box of this one.
    pub fn wrap(&self, about: &str, key: &Key) -> Vec<u8> { self.seal(about, &key.0) }
    pub fn unwrap(&self, about: &str, sealed: &[u8]) -> Option<Key> { Key::from(&self.open(about, sealed)?) }

    /// Two halves that say nothing alone.
    pub fn halves(&self) -> [Key; 2] {
        let one = Key::new();
        let other = one.join(self);
        [one, other]
    }

    pub fn join(&self, other: &Key) -> Key {
        let mut b = self.0;
        for (x, y) in b.iter_mut().zip(other.0) { *x ^= y }
        Key(b)
    }
}

/// The half of a pair that everybody may know.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Public(pub [u8; 32]);

/// What a person has, or a device that asks to be let in.
#[derive(Clone)]
pub struct Pair {
    secret: Key,
    pub public: Public,
}

impl fmt::Debug for Pair {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("Pair") }
}

fn shared(secret: &Key, public: &Public) -> Option<Key> {
    let mine = PrivateKey::from_private_key(&X25519, &secret.0).ok()?;
    // It refuses the few public keys that would give the same secret with everybody.
    agree(&mine, UnparsedPublicKey::new(&X25519, public.0), (), |b| Key::from(b).ok_or(())).ok()
}

impl Pair {
    /// The one that belongs to the secret of a person. It is the same on each of their devices.
    pub fn of(secret: &Key) -> Pair {
        let secret = secret.of("pair");
        let p = PrivateKey::from_private_key(&X25519, &secret.0).ok().and_then(|k| k.compute_public_key().ok()).expect("any 32 bytes are a key");
        Pair { public: Public(p.as_ref().try_into().expect("a public key has 32 bytes")), secret }
    }

    /// One that is used once.
    pub fn new() -> Pair { Pair::of(&Key::new()) }

    /// A box that only `to` opens, and that shows them that it came from here. `None` when theirs isn't a key that anybody can have.
    pub fn seal(&self, to: &Public, about: &str, words: &[u8]) -> Option<Vec<u8>> {
        let once = Pair::new();
        let key = between([shared(&once.secret, to)?, shared(&self.secret, to)?], &once.public, &self.public, to);
        Some([&[KIND][..], &once.public.0, &key.seal(about, words)].concat())
    }

    /// `None` when it is for somebody else, or was sealed by anybody but `from`.
    pub fn open(&self, from: &Public, about: &str, sealed: &[u8]) -> Option<Vec<u8>> {
        let once = Public(sealed.get(1..33)?.try_into().ok()?);
        if sealed[0] != KIND { return None }
        between([shared(&self.secret, &once)?, shared(&self.secret, from)?], &once, from, &self.public).open(about, &sealed[33..])
    }

    pub fn wrap(&self, to: &Public, about: &str, key: &Key) -> Option<Vec<u8>> { self.seal(to, about, &key.0) }
    pub fn unwrap(&self, from: &Public, about: &str, sealed: &[u8]) -> Option<Key> { Key::from(&self.open(from, about, sealed)?) }
}

fn between(both: [Key; 2], once: &Public, from: &Public, to: &Public) -> Key {
    stretch(&[once.0, from.0, to.0].concat(), &[both[0].0, both[1].0].concat(), "box")
}

impl Public {
    pub fn from(b: &[u8]) -> Option<Public> { Some(Public(b.try_into().ok()?)) }

    /// Letters that two people, or one person with two devices, compare. They come from the key of the new device and the one of the
    /// person, so they differ when our server gave either side another one. It could choose both, and look for two that go together. That is
    /// why there are twenty-four: it would take some 2^60 tries, while the device waits. With twelve it was 2^30, which is nothing.
    pub fn letters(&self, person: &Public) -> String {
        let h = digest::digest(&digest::SHA256, &[b"sandstone letters ", &self.0[..], &person.0].concat());
        groups(&spell(h.as_ref(), 24))
    }
}

// Letters that somebody reads out or types. There is no I, L, O or U, so none looks like another one.

const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn spell(b: &[u8], n: usize) -> String {
    (0..n).map(|i| {
        let at = i * 5;
        let two = u16::from(b[at / 8]) << 8 | u16::from(b.get(at / 8 + 1).copied().unwrap_or(0));
        LETTERS[usize::from(two >> (11 - at % 8) & 31)] as char
    }).collect()
}

fn groups(s: &str) -> String { s.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).expect("only our letters")).collect::<Vec<_>>().join("-") }

/// The key on paper: thirty letters by chance, and two that say whether they were typed right.
#[derive(Clone, PartialEq, Eq)]
pub struct Recovery(String);

impl fmt::Debug for Recovery {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("Recovery") }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typo {
    /// So many letters are missing, or too many when it is less than none.
    Missing(i32),
    /// All are there and at least one is wrong.
    Wrong,
}

fn check(letters: &str) -> String { spell(digest::digest(&digest::SHA256, format!("sandstone recovery {letters}").as_bytes()).as_ref(), 2) }

impl Recovery {
    pub fn new() -> Recovery {
        let s = spell(&random::<19>(), 30);
        let c = check(&s);
        Recovery(s + &c)
    }

    /// From what somebody typed, or from the file with everything around it.
    pub fn read(s: &str) -> Result<Recovery, Typo> {
        // In our file it is on a line of its own.
        let line = s.lines().find_map(|l| Self::plain(l).ok());
        line.map_or_else(|| Self::plain(s), Ok)
    }

    fn plain(s: &str) -> Result<Recovery, Typo> {
        let mut all = String::new();
        for c in s.chars() {
            match c.to_ascii_uppercase() {
                'O' => all.push('0'),
                'I' | 'L' => all.push('1'),
                'U' => all.push('V'),
                c if c.is_ascii() && LETTERS.contains(&(c as u8)) => all.push(c),
                c if c.is_whitespace() || matches!(c, '-' | '\u{2010}'..='\u{2015}' | '\u{200b}' | '\u{feff}') => {}
                _ => return Err(Typo::Wrong),
            }
        }
        if all.len() != 32 { return Err(Typo::Missing(32 - i32::try_from(all.len()).unwrap_or(i32::MAX))) }
        if check(&all[..30]) != all[30..] { return Err(Typo::Wrong) }
        Ok(Recovery(all))
    }

    pub fn shown(&self) -> String { groups(&self.0) }

    /// What seals the secret of the person with it. The letters are chance enough that nothing has to make it slow.
    pub fn key(&self) -> Key { stretch(&[], &self.0.as_bytes()[..30], "recovery") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune_base64::STANDARD;

    fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

    #[test]
    fn a_box_opens_only_with_its_key_and_what_it_is_about() {
        let (a, b) = (Key::new(), Key::new());
        let mut x = a.seal("note 1 name", b"Harbour");
        assert_eq!(x.len(), 7 + MORE);
        assert_eq!(a.open("note 1 name", &x).unwrap(), b"Harbour");
        assert!(b.open("note 1 name", &x).is_none() && a.open("note 2 name", &x).is_none() && a.open("", &x).is_none());
        // Not one bit of it can be changed, and nothing cut off or put after it.
        for i in 0..x.len() * 8 {
            x[i / 8] ^= 1 << (i % 8);
            assert!(a.open("note 1 name", &x).is_none(), "bit {i}");
            x[i / 8] ^= 1 << (i % 8);
        }
        for n in 0..x.len() { assert!(a.open("note 1 name", &x[..n]).is_none()) }
        x.push(0);
        assert!(a.open("note 1 name", &x).is_none());
        // The same words never look the same.
        assert_ne!(a.seal("", b"x"), a.seal("", b"x"));
        assert_eq!(a.open("", &a.seal("", b"")).unwrap(), b"");
    }

    #[test]
    fn only_the_one_it_is_for_opens_it() {
        let (ana, ben, eve) = (Pair::new(), Pair::new(), Pair::new());
        let k = Key::new();
        let from = &ben.public;
        let mut x = ben.wrap(&ana.public, "space 7 key 1", &k).unwrap();
        assert_eq!(ana.unwrap(from, "space 7 key 1", &x), Some(k.clone()));
        assert!(eve.unwrap(from, "space 7 key 1", &x).is_none() && ana.unwrap(from, "space 7 key 2", &x).is_none());
        // Whoever knows only the public halves, as our server does, can't say it came from somebody else.
        assert!(ana.unwrap(&eve.public, "space 7 key 1", &x).is_none());
        assert!(ana.unwrap(from, "space 7 key 1", &eve.wrap(&ana.public, "space 7 key 1", &k).unwrap()).is_none());
        for i in 0..x.len() * 8 {
            x[i / 8] ^= 1 << (i % 8);
            // The highest bit of a public key isn't used, but it is in what the key is made from.
            assert!(ana.unwrap(from, "space 7 key 1", &x).is_none(), "bit {i}");
            x[i / 8] ^= 1 << (i % 8);
        }
        for n in 0..x.len() { assert!(ana.open(from, "space 7 key 1", &x[..n]).is_none()) }
        // The server can't hand out one that everybody shares.
        assert!(ana.seal(&Public([0; 32]), "", b"x").is_none());
        let mut one = [0; 32];
        one[0] = 1;
        assert!(ana.seal(&Public(one), "", b"x").is_none());
    }

    #[test]
    fn the_letters_show_when_somebody_is_in_between() {
        let (new, ana, eve) = (Pair::new().public, Pair::new().public, Pair::new().public);
        assert_eq!((new.letters(&ana).len(), new.letters(&ana)), (29, new.letters(&ana)));
        assert!(new.letters(&ana) != eve.letters(&ana) && new.letters(&ana) != new.letters(&eve) && new.letters(&ana) != ana.letters(&new));
    }

    #[test]
    fn a_file_is_sealed_the_same_way_each_time() {
        let k = Key::new();
        assert_eq!(k.seal_once("file 3", b"a picture"), k.seal_once("file 3", b"a picture"));
        assert_eq!(k.open("file 3", &k.seal_once("file 3", b"a picture")).unwrap(), b"a picture");
        assert_ne!(Key::new().seal_once("file 3", b"a picture"), k.seal_once("file 3", b"a picture"));
    }

    #[test]
    fn halves_say_nothing_alone() {
        let k = Key::new();
        let [a, b] = k.halves();
        assert!(a.join(&b) == k && a != k && b != k && k.halves()[0] != a);
    }

    #[test]
    fn a_recovery_key_is_read_as_people_type_it() {
        let r = Recovery::new();
        let s = r.shown();
        assert_eq!((s.len(), s.matches('-').count()), (39, 7));
        for t in [s.clone(), s.to_lowercase(), s.replace('-', " "), s.replace('-', ""), format!("  {s}\n"), s.replace('0', "O").replace('1', "l"), s.replace('-', "\u{2013}")] {
            assert_eq!(Recovery::read(&t), Ok(r.clone()), "{t}");
        }
        assert_eq!(Recovery::read(&format!("Sandstone recovery key\nana@example.com, 3 January 2027\n\n    {s}\n\nKeep it somewhere safe.\n")), Ok(r.clone()));
        assert_eq!(Recovery::read(&s[..34]), Err(Typo::Missing(4)));
        assert_eq!(Recovery::read(&format!("{s}77")), Err(Typo::Missing(-2)));
        assert_eq!(Recovery::read(""), Err(Typo::Missing(32)));
        assert_eq!(Recovery::read("what?"), Err(Typo::Wrong));
        // Two letters that changed places are found nearly always. By chance one in 1,024 isn't, so that is counted over many keys: about
        // 9,000 swaps, of which some nine are missed.
        let missed: usize = (0..300).map(|_| {
            let r = Recovery::new();
            let b = r.0.as_bytes();
            (0..31).filter(|&i| b[i] != b[i + 1]).filter(|&i| {
                let mut c = b.to_vec();
                c.swap(i, i + 1);
                Recovery::read(std::str::from_utf8(&c).unwrap()).is_ok()
            }).count()
        }).sum();
        assert!(missed < 40, "{missed}");
        assert!(r.key() == Recovery::read(&s).unwrap().key() && r.key() != Recovery::new().key());
    }

    #[test]
    fn secrets_are_never_written_out() {
        let k = Key([7; 32]);
        let all = format!("{k:?} {:?} {:?}", Pair::of(&k), Recovery::new());
        assert_eq!(all, "Key Pair Recovery");
    }

    /// Made by tools/sealed.mjs, which does the same with another library. What was sealed once has to open for ever.
    #[test]
    fn the_boxes_of_before_open() {
        let k = Key(std::array::from_fn(|i| i as u8));
        let all: std::collections::HashMap<&str, &str> = include_str!("../tests/sealed.txt").lines().filter_map(|l| l.split_once(' ')).collect();
        let b = |name: &str| STANDARD.decode(all[name].as_bytes()).unwrap();
        assert_eq!(hex(k.of("note 12").bytes()), all["of"]);
        assert_eq!(k.open("note 12 name", &b("box")).unwrap(), "Harbour Tower \u{1f3d7}".as_bytes());
        let p = Pair::of(&k);
        assert_eq!(hex(&p.public.0), all["public"]);
        let from = Pair::of(&k.of("somebody else")).public;
        assert_eq!(p.public.letters(&from), all["letters"]);
        assert_eq!(p.open(&from, "space 7 key 1", &b("to")).unwrap(), b"for you");
        assert_eq!(STANDARD.encode(&k.seal_once("file 3", b"a picture")), all["once"]);
        let r = Recovery::read(all["recovery"]).unwrap();
        assert_eq!(hex(r.key().bytes()), all["recovery-key"]);
    }
}
