//! What goes over the connection: four bytes with the length of a head, the head as JSON, and then any bytes.
//! The server describes it in `live/wire.go`. Ids are written as text, because JSON numbers can't hold them.

use std::collections::BTreeMap;

use rune_base64::STANDARD;
use rune_json::{Value, json};

use super::words::{ItemKind, Seat, Why, Word};
use crate::agents;
use crate::lock::Public;

/// Details of an item, each as JSON.
pub type Data = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Say {
    pub t: Word,
    pub n: i64,
    pub space: i64,
    pub item: i64,
    pub seq: i64,
    /// How often the item went to another space.
    pub moves: i64,
    pub kind: ItemKind,
    pub parent: i64,
    pub data: Data,
    pub gone: bool,
    /// What another device of this person is called.
    pub device: String,
    pub by: i64,
    pub at: i64,
    pub let_in: String,
    pub has: Option<Vec<i64>>,
    /// What is in a space, in one short word: how many, and their numbers put together.
    pub sum: String,
    /// How far this person has seen what others did, by item.
    pub seen: BTreeMap<i64, i64>,
    pub conn: i64,
    pub long: bool,
    pub code: Why,
    pub why: String,
    /// Which line about what agents did, in the order they came.
    pub did: i64,
    pub yes: bool,
    /// Where a change that is asked about would be.
    pub spots: Vec<(i64, i64)>,
    pub me: Option<Me>,
    pub body: Vec<u8>,
}

/// Somebody, their spaces and who is in them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Me {
    pub id: i64,
    /// The address that signs them in, and all of theirs, that one first.
    pub email: String,
    pub emails: Vec<String>,
    pub name: String,
    pub plus: bool,
    /// Paid until then, and when it was stopped, the day it ends.
    pub until: i64,
    pub ends: i64,
    pub bytes: i64,
    pub quota: i64,
    pub spaces: Vec<Space>,
    pub invites: Vec<Invite>,
    /// When the server was put back from a backup, and the time before that.
    pub epoch: i64,
    pub before: i64,
    /// Their agents that aren't on their computer, also those that were disconnected.
    pub agents: Vec<Far>,
    /// All of them are stopped for now.
    pub paused: bool,
    /// Agents can sign in on the web there.
    pub on_web: bool,
    /// Where Google and others can ask for our dates.
    pub links: Vec<Link>,
    /// For an agent, whoever it works for.
    pub works_for: String,
    /// Their public key, once they have one, and whether they said that they kept the recovery key.
    pub public: Option<Public>,
    pub saved: bool,
    /// The person they trust.
    pub helper: Option<Helper>,
    /// Their devices that ask to be let in, and people who trust them and ask for help.
    pub doors: Vec<Door>,
    pub asked: Vec<Door>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Helper {
    pub name: String,
    pub email: String,
    pub public: Option<Public>,
}

/// A device that has no keys yet and asks for them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Door {
    pub id: i64,
    pub device: i64,
    /// What the device is called, or who asks for help.
    pub name: String,
    pub email: String,
    pub public: Option<Public>,
    pub at: i64,
    /// The person they trust was asked too.
    pub help: bool,
    /// The secret from another device, and the two halves of it once somebody helped. For whoever helps, their half.
    pub sealed: Vec<u8>,
    pub helped: Vec<u8>,
    pub half: Vec<u8>,
    /// The key of whoever asks for help.
    pub person: Option<Public>,
}

/// The key of a space, as the server has it for this person.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys {
    /// The number of the newest, and of the newest that was sealed for them.
    pub n: i64,
    pub has: i64,
    pub sealed: Vec<u8>,
    /// Who sealed it, and with which key.
    pub by: i64,
    pub giver: Option<Public>,
    /// Each key before that, in a box of the one after it.
    pub before: Vec<Vec<u8>>,
    /// Somebody was removed, so there has to be another one.
    pub turn: bool,
    pub roster: Vec<u8>,
    /// What is still there from before there were keys.
    pub bare: Vec<i64>,
}

/// The keys of one thing for a guest or an agent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Given {
    pub item: i64,
    pub by: i64,
    pub giver: Option<Public>,
    pub sealed: Vec<u8>,
}

/// An agent on a server, a build machine or the web.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Far {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub web: bool,
    pub live: bool,
    pub seen: i64,
    /// From where that was.
    pub place: String,
    pub rules: Vec<Rule>,
    pub public: Option<Public>,
    /// Which key of each place it has: the space, the item in it, and the number.
    pub boxes: Vec<(i64, i64, i64)>,
}

/// What an agent may do in a folder of a space, or in all of it for item 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub space: i64,
    pub item: i64,
    pub level: agents::Level,
}

/// Which of our languages this app speaks to the server. It gets the next number when an app from before would lose or
/// break something of a newer one. The server then asks the older ones to be updated, see `OLDEST_APP` there, or keeps them from doing that.
/// Since 3 a canvas can be in a folder. The ones before say that it is in none, and the server lets it stay where it is.
pub const SPEAKS: &str = "3";

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub item: u64,
    /// The end of its link.
    pub slug: String,
    /// Search engines may show it.
    pub found: bool,
}

/// A private link to our dates, for one space or for all of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub id: i64,
    pub space: Option<i64>,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Space {
    pub id: i64,
    pub name: String,
    /// What is on its badge. An older server doesn't say.
    pub look: Option<String>,
    pub personal: bool,
    pub role: Role,
    /// The number of its last change in the backup.
    pub back: i64,
    /// Changes are taken, because whoever pays for them does.
    pub open: bool,
    /// Somebody pays for everybody in it, and for its owner, what that is.
    pub paid: bool,
    pub bill: Option<Bill>,
    /// What this person may do in all of it. A guest may what was said about each thing.
    pub level: Level,
    /// For a private folder, the space it is in.
    pub within: i64,
    /// Which of their addresses they are in it with.
    pub seen_as: String,
    /// Which one it is of those that had this number, one after the other. An older server doesn't say.
    pub made: String,
    /// The notes in it that anybody with the link can read.
    pub pages: Vec<Page>,
    pub people: Vec<Person>,
    /// Agents that were let in. Nobody shares with them or gives them notes, but they have names.
    pub helpers: Vec<Person>,
    /// What a guest was let into.
    pub lets: Vec<Let>,
    /// For an agent, what it was let to do, and what its person may do where that is a guest.
    pub rules: Vec<Rule>,
    pub most: Vec<Let>,
    /// Its key, once it has one. A guest has only those of what they were let into.
    pub ring: Option<Keys>,
    pub boxes: Vec<Given>,
    /// Nothing in it is from before there were keys.
    pub whole: bool,
    /// This device can't read it yet.
    pub dark: bool,
}

/// What the owner of a space pays for everybody in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bill {
    pub until: i64,
    /// When it ends, if it does.
    pub ends: i64,
    pub seats: i64,
    /// The card was refused, and is tried again for a while.
    pub due: bool,
    /// The one who had the space before pays it until it ends.
    pub other: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    Owner,
    Member,
    #[default]
    Guest,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub role: Role,
    /// What a member may do.
    pub level: Level,
    pub lets: Vec<Let>,
    /// For an agent, whose it is.
    pub of: i64,
    pub public: Option<Public>,
    /// The newest key of the space that they have, and for a guest the one of each thing.
    pub has: i64,
    pub boxes: Vec<(i64, i64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Let {
    pub item: i64,
    pub level: Level,
}

/// What somebody may do with a note or a folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Read,
    Comment,
    #[default]
    Edit,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Read, Level::Comment, Level::Edit];

    pub fn id(self) -> &'static str {
        match self {
            Level::Read => "read",
            Level::Comment => "comment",
            Level::Edit => "edit",
        }
    }

    pub fn read(s: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|l| l.id() == s)
    }
}

/// What a member may do. An older server says nothing, and everybody writes there. One that says something else knows more than this app,
/// which then doesn't offer what may be refused.
fn level(v: &Value) -> Level {
    match &*text(v, "level") { "" => Level::Edit, l => Level::read(l).unwrap_or(Level::Read) }
}

/// An invitation that wasn't answered yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Invite {
    pub id: i64,
    pub space: String,
    pub by: String,
    pub level: Seat,
    pub kind: ItemKind,
    pub name: String,
    /// The space and what in it, by number.
    pub at: i64,
    pub item: i64,
    pub n: i64,
    pub sealed: Vec<u8>,
    pub giver: Option<Public>,
    /// Which of their addresses it was sent to, and whether somebody pays for everybody there.
    pub to: String,
    pub paid: bool,
    /// For a private folder, the space it is in, and who lets them in.
    pub within: i64,
    pub who: i64,
}

impl Invite {
    /// To everything in a space, and not to one thing.
    pub fn whole(&self) -> bool { self.item == 0 && (self.level == Seat::Member || self.kind == ItemKind::Space) }
}

pub fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_owned()
}

/// What an item is, and what a message is about.
pub fn kind(v: &Value) -> ItemKind { ItemKind::from(&*text(v, "kind")) }
pub fn word(v: &Value) -> Word { Word::from(&*text(v, "t")) }

/// An id, which is text.
pub fn id(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(|x| x.as_str()).and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// How often something was moved begins with the time at which it was made, in milliseconds. The last three digits count from there.
pub const A_MOVE: i64 = 1000;

/// Whether it was gone from the server in between, and made again after that.
pub fn is_remade(before: i64, now: i64) -> bool { now / A_MOVE > before / A_MOVE }

pub fn num(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(|x| x.as_i64()).unwrap_or(0)
}

pub fn yes(v: &Value, k: &str) -> bool {
    v.get(k).and_then(|x| x.as_bool()).unwrap_or(false)
}

/// What is in a box, which goes as base64.
pub fn bytes(v: &Value, k: &str) -> Vec<u8> {
    v.get(k).and_then(|x| x.as_str()).and_then(|s| STANDARD.decode(s.as_bytes()).ok()).unwrap_or_default()
}

pub fn public(v: &Value, k: &str) -> Option<Public> { Public::from(&bytes(v, k)) }

fn door(v: &Value) -> Door {
    Door { id: id(v, "id"), device: id(v, "device"), name: text(v, "name"), email: text(v, "email"), public: public(v, "public"), at: num(v, "at"), help: yes(v, "help"), sealed: bytes(v, "box"), helped: bytes(v, "helped"), half: bytes(v, "half"), person: public(v, "person") }
}

fn ring(v: &Value) -> Option<Keys> {
    let v = v.get("ring").filter(|r| matches!(r, Value::Object(_)))?;
    let before = list(v, "before", |b| STANDARD.decode(b.as_str()?.as_bytes()).ok());
    Some(Keys { n: num(v, "n"), has: num(v, "has"), sealed: bytes(v, "box"), by: id(v, "by"), giver: public(v, "giver"), before, turn: yes(v, "turn"), roster: bytes(v, "roster"), bare: list(v, "bare", |i| i.as_str()?.parse().ok()) })
}

fn list<T>(v: &Value, k: &str, f: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    v.get(k).and_then(|x| x.as_array()).unwrap_or_default().iter().filter_map(f).collect()
}

/// A JSON object, value by value.
pub fn data(v: Option<&Value>) -> Data {
    let Some(Value::Object(all)) = v else { return Data::new() };
    all.iter().filter_map(|(k, v)| Some((k.to_string(), rune_json::to_string(v).ok()?))).collect()
}

/// The other way round.
pub fn object(d: &Data) -> String {
    super::shape::joined(d)
}

fn role(v: &Value) -> Role {
    match text(v, "role").as_str() {
        "owner" => Role::Owner,
        "member" => Role::Member,
        _ => Role::Guest,
    }
}

fn lets(v: &Value, k: &str) -> Vec<Let> {
    list(v, k, |l| Some(Let { item: id(l, "item"), level: Level::read(&text(l, "level"))? }))
}

/// What the person of an agent may do as a guest.
fn lets_of(v: &Value) -> Vec<Let> {
    lets(v, "most")
}

fn rules(v: &Value, k: &str, space: i64) -> Vec<Rule> {
    list(v, k, |l| Some(Rule { space: if space == 0 { id(l, "space") } else { space }, item: id(l, "item"), level: agents::Level::read(&text(l, "level"))? }))
}

impl Me {
    pub fn read(v: &Value) -> Me {
        let (me, works_for) = (id(v, "id"), text(v, "for"));
        let far = !works_for.is_empty();
        Me {
            paused: yes(v, "paused"),
            on_web: yes(v, "web"),
            links: list(v, "links", |l| Some(Link { id: id(l, "id"), space: Some(id(l, "space")).filter(|x| *x != 0), url: text(l, "url") })),
            agents: list(v, "agents", |a| Some(Far { id: id(a, "id"), name: text(a, "name"), kind: text(a, "kind"), web: yes(a, "web"), live: yes(a, "live"), seen: num(a, "seen"), place: text(a, "place"), rules: rules(a, "lets", 0),
                public: public(a, "public"), boxes: list(a, "lets", |l| Some((id(l, "space"), id(l, "item"), num(l, "n")))) })),
            public: public(v, "public"), saved: yes(v, "saved"), doors: list(v, "doors", |d| Some(door(d))), asked: list(v, "asked", |d| Some(door(d))),
            helper: v.get("helper").filter(|h| matches!(h, Value::Object(_))).map(|h| Helper { name: text(h, "name"), email: text(h, "email"), public: public(h, "public") }),
            works_for,
            id: id(v, "id"), email: text(v, "email"), emails: list(v, "emails", |e| e.as_str().map(str::to_owned)), name: text(v, "name"), plus: yes(v, "plus"), until: num(v, "until"), ends: num(v, "ends"), epoch: num(v, "epoch"), before: num(v, "before"), bytes: num(v, "bytes"), quota: num(v, "quota"),
            spaces: list(v, "spaces", |s| {
                let all = list(s, "people", |p| Some((text(p, "role") == "agent", Person { id: id(p, "id"), name: text(p, "name"), email: text(p, "email"), role: role(p), level: level(p), lets: lets(p, "let"), of: id(p, "of"),
                    public: public(p, "public"), has: num(p, "has"), boxes: list(p, "let", |l| Some((id(l, "item"), num(l, "n")))) })));
                let (helpers, people): (Vec<_>, Vec<_>) = all.into_iter().partition(|p| p.0);
                let [helpers, people] = [helpers, people].map(|x| x.into_iter().map(|p| p.1).collect::<Vec<Person>>());
                let person = helpers.iter().find(|p| p.id == me).map(|p| p.of);
                let (personal, role) = (yes(s, "personal"), role(s));
                // What somebody shares out of their own Personal can't be called that here.
                let name = match people.iter().find(|p| p.role == Role::Owner) {
                    Some(p) if personal && role != Role::Owner && person != Some(p.id) => format!("From {}", p.name),
                    _ => text(s, "name"),
                };
                let space = id(s, "id");
                let rules = if far { rules(s, "let", space) } else { Vec::new() };
                // For syncing an agent is a guest: it can send something, or not.
                let lets = if far {
                    rules.iter().filter(|r| r.level > agents::Level::Off).map(|r| Let { item: r.item, level: if r.level > agents::Level::Read { Level::Edit } else { Level::Read } }).collect()
                } else { lets(s, "let") };
                let boxes = list(s, "let", |l| Some(Given { item: id(l, "item"), by: id(l, "sealer"), giver: public(l, "giver"), sealed: bytes(l, "box") }).filter(|g| !g.sealed.is_empty()));
                Some(Space { ring: ring(s), boxes, whole: yes(s, "whole"), dark: false, id: space, name, look: s.get("look").and_then(Value::as_str).map(str::to_owned), personal, role, back: num(s, "back"), open: yes(s, "open"), paid: yes(s, "paid"), level: level(s), within: id(s, "within"), seen_as: text(s, "as"), made: match num(s, "made") { 0 => String::new(), n => n.to_string() },
                    bill: s.get("bill").filter(|b| matches!(b, Value::Object(_))).map(|b| Bill { until: num(b, "until"), ends: num(b, "ends"), seats: num(b, "seats"), due: yes(b, "due"), other: yes(b, "other") }), lets, rules, most: lets_of(s), helpers, people, pages: list(s, "pages", |p| Some(Page { item: id(p, "item") as u64, slug: text(p, "slug"), found: yes(p, "found") })) })
            }),
            invites: list(v, "invites", |i| Some(Invite { id: id(i, "id"), space: text(i, "space"), by: text(i, "by"), level: Seat::from(&*text(i, "level")), kind: kind(i), name: text(i, "name"),
                at: id(i, "in"), item: id(i, "item"), n: num(i, "n"), sealed: bytes(i, "box"), giver: public(i, "giver"), to: text(i, "to"), paid: yes(i, "paid"), within: id(i, "within"), who: id(i, "who") })),
        }
    }

    /// Something of theirs syncs: they pay for themselves, or are in a space that somebody pays for.
    pub fn covered(&self) -> bool { self.plus || self.spaces.iter().any(|x| x.paid && x.role != Role::Guest) }

    /// This is an agent, and not a person.
    pub fn is_agent(&self) -> bool {
        !self.works_for.is_empty()
    }

    /// Whoever a note is for when somebody says "me": an agent means the person it works for.
    pub fn person(&self) -> i64 {
        if !self.is_agent() {
            return self.id;
        }
        self.spaces.iter().flat_map(|s| &s.helpers).find(|p| p.id == self.id).map_or(self.id, |p| p.of)
    }

    /// Which of their spaces is Personal is what this device knows, and not what the server says by now.
    pub fn pin(&mut self, personal: Option<i64>) {
        let Some(at) = personal else { return };
        for s in self.spaces.iter_mut().filter(|s| s.role == Role::Owner || s.id == at) { s.personal = s.id == at }
    }

    /// Their own. As a guest somebody also sees the one of whoever let them in.
    pub fn personal(&self) -> Option<i64> {
        self.spaces.iter().find(|s| s.personal && s.role == Role::Owner).map(|s| s.id)
    }

    pub fn space(&self, id: i64) -> Option<&Space> {
        self.spaces.iter().find(|s| s.id == id)
    }
}

/// Reads a message, or gives nothing for one that is cut off.
pub fn unpack(b: &[u8]) -> Option<(Say, String)> {
    let n = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize;
    let head = std::str::from_utf8(b.get(4..4usize.checked_add(n)?)?).ok()?;
    let v = rune_json::parse_owned(head).ok()?;
    let has = v.get("has").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()?.parse().ok()).collect());
    let say = Say {
        t: word(&v), n: num(&v, "n"), space: id(&v, "space"), item: id(&v, "item"), seq: num(&v, "seq"), moves: num(&v, "moves"), kind: kind(&v), parent: id(&v, "parent"), data: data(v.get("data")),
        gone: yes(&v, "gone"), device: text(&v, "device"), by: id(&v, "by"), at: num(&v, "at"), let_in: text(&v, "as"), has, sum: text(&v, "sum"), conn: num(&v, "conn"), long: yes(&v, "long"), code: Why::from(&*text(&v, "code")), why: text(&v, "why"),
        seen: if let Some(Value::Object(all)) = v.get("seen") { all.iter().filter_map(|(k, v)| Some((k.parse().ok()?, v.as_i64()?))).collect() } else { BTreeMap::new() },
        did: num(&v, "did"), yes: yes(&v, "yes"), spots: list(&v, "spots", |s| Some((id(s, "space"), id(s, "item")))),
        me: v.get("me").filter(|m| matches!(m, Value::Object(_))).map(Me::read), body: b[4 + n..].to_vec(),
    };
    // Kept as it came, to be written to the disk: what is said about somebody, or the whole head.
    let kept = if say.me.is_some() { v.get("me").and_then(|m| rune_json::to_string(m).ok()).unwrap_or_default() } else { head.to_owned() };
    Some((say, kept))
}

pub fn pack(head: &str, body: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(4 + head.len() + body.len());
    b.extend_from_slice(&(head.len() as u32).to_be_bytes());
    b.extend_from_slice(head.as_bytes());
    b.extend_from_slice(body);
    b
}

/// A message without any details.
pub fn ask(t: Word, n: i64, item: i64, body: &[u8]) -> Vec<u8> {
    let v = json!({ "t": t.as_str(), "n": n, "item": item.to_string() });
    pack(&rune_json::to_string(&v).unwrap_or_default(), body)
}

/// Changes of the words of something. `after` is the number of what made it, when that has no answer yet: the server takes both or none.
/// With `first` it takes them only when there are no words of it yet.
pub fn up(n: i64, item: i64, after: Option<i64>, first: bool, body: &[u8]) -> Vec<u8> {
    let mut v = json!({ "t": Word::Up.as_str(), "n": n, "item": item.to_string() });
    if let (Some(a), Value::Object(o)) = (after, &mut v) { o.extend([("after".to_owned(), Value::from(a))]) }
    if let (true, Value::Object(o)) = (first, &mut v) { o.extend([("first".to_owned(), Value::from(true))]) }
    pack(&rune_json::to_string(&v).unwrap_or_default(), body)
}

pub fn seen(item: i64, until: i64) -> Vec<u8> {
    pack(&rune_json::to_string(&json!({ "t": Word::Seen.as_str(), "item": item.to_string(), "until": until })).unwrap_or_default(), &[])
}

pub fn snap(n: i64, item: i64, through: i64, body: &[u8]) -> Vec<u8> {
    let v = json!({ "t": Word::Snap.as_str(), "n": n, "item": item.to_string(), "through": through });
    pack(&rune_json::to_string(&v).unwrap_or_default(), body)
}

/// An agent asks whether it may change these places. The bytes are the card.
pub fn wants(n: i64, spots: &[(i64, i64)], card: &[u8]) -> Vec<u8> {
    let spots = spots.iter().map(|(space, item)| json!({ "space": space.to_string(), "item": item.to_string() })).collect();
    pack(&rune_json::to_string(&json!({ "t": Word::Ask.as_str(), "n": n, "spots": Value::Array(spots) })).unwrap_or_default(), card)
}

pub fn answer(n: i64, id: i64, yes: bool) -> Vec<u8> {
    pack(&rune_json::to_string(&json!({ "t": Word::Answer.as_str(), "n": n, "item": id.to_string(), "yes": yes })).unwrap_or_default(), &[])
}

/// What this device has: how far of each space, and which line about agents was the last.
pub fn hello(at: &[(i64, i64, String)], did: i64) -> Vec<u8> {
    let at = at.iter().map(|(space, seq, as_)| json!({ "space": space.to_string(), "seq": *seq, "as": as_.as_str() })).collect();
    pack(&rune_json::to_string(&json!({ "t": Word::Hello.as_str(), "at": Value::Array(at), "did": did })).unwrap_or_default(), &[])
}
