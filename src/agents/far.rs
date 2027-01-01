//! Agents that aren't on this computer: on a server, a build machine or the web. The server has them, with what they
//! may do and what they did, so every device of their person shows the same. This is that person's side.

use rune::Tx;
use rune_json::{Value, json};

use super::{Agent, Ask, Spot, To, acts, ops};
use crate::app::App;
use crate::spaces;
use crate::stage::Stage;
use crate::store::Did;
use crate::sync::line::{Line as Wire, News};
use crate::sync::wire::{self, Me};

/// What is only about one that is elsewhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct There {
    pub item: i64,
    pub kind: String,
    /// It signed in on the web, and has no key.
    pub web: bool,
    /// From where it was used last.
    pub place: String,
}

/// How its name in our lists begins. Agents on this computer have letters.
pub fn id(item: i64) -> String {
    format!("@{item}")
}

pub fn is(who: &str) -> bool {
    who.starts_with('@')
}

/// The space as this device knows it, where Personal has no number.
fn ours(me: &Me, space: i64) -> spaces::Id {
    Some(space).filter(|x| Some(*x) != me.personal()).map(|x| x as u64)
}

fn theirs(me: &Me, space: spaces::Id) -> Option<i64> {
    space.map_or_else(|| me.personal(), |x| Some(x as i64))
}

/// Puts the agents that the server has beside those on this computer.
pub(crate) fn met(s: &mut App, was: Option<&Me>) {
    let Some(me) = s.sync.me.clone().filter(|m| !m.is_agent()) else {
        s.agents.others.clear();
        return;
    };
    let old = std::mem::take(&mut s.agents.others);
    s.agents.others = me.agents.iter().map(|a| {
        let id = id(a.id);
        let levels = match old.iter().find(|o| o.id == id).filter(|_| s.agents.telling.contains(&id)) {
            // What was chosen a moment ago is still on its way there.
            Some(o) => o.levels.clone(),
            None => a.rules.iter().map(|r| (if r.item == 0 { Spot::Space(ours(&me, r.space)) } else { Spot::Folder(r.item as u64) }, r.level)).collect(),
        };
        Agent { id, name: a.name.clone(), on: a.live, seen: Some(a.seen).filter(|x| *x > 0), levels, free: Vec::new(), there: Some(There { item: a.id, kind: a.kind.clone(), web: a.web, place: a.place.clone() }) }
    }).collect();
    // Stopped or let go on another device.
    if was.is_some_and(|w| w.paused != me.paused) && s.agents.paused != me.paused {
        s.agents.paused = me.paused;
        s.keep_agents();
    }
    super::settle(s);
}

/// One of them gets the keys of a place, or not any more. Only for what was chosen on a device: what the server says that it may do
/// is shown, and gives it nothing.
pub(crate) fn give(s: &mut App, who: &str, at: Spot, yes: bool) {
    let (Some(me), Some(item)) = (s.sync.me.as_ref(), s.agents.get(who).and_then(|a| Some(a.there.as_ref()?.item))) else { return };
    let place = match at {
        Spot::Space(x) => theirs(me, x).map(|x| (x, 0)),
        Spot::Folder(f) => s.folder(f).and_then(|x| Some((theirs(me, x.space)?, f as i64))),
    };
    let Some((space, thing)) = place else { return };
    s.with_keys(move |db, me| crate::sync::keys::agent_may(db, me, item, space, thing, yes));
}

/// Tells the server what one of them may do now. Choices that follow quickly go one after the other, so the last one
/// is what counts.
pub(crate) fn tell(s: &mut App, who: &str) {
    if !s.agents.telling.insert(who.to_owned()) {
        s.agents.changed.insert(who.to_owned());
        return;
    }
    let (Some(me), Some(a)) = (s.sync.me.as_ref(), s.agents.get(who)) else { return };
    let Some(t) = &a.there else { return };
    let lets = a.levels.iter().filter_map(|(at, l)| {
        let (space, item) = match at {
            Spot::Space(x) => (theirs(me, *x)?, 0),
            Spot::Folder(f) => (theirs(me, s.folder(*f)?.space)?, *f),
        };
        Some(json!({ "space": space.to_string(), "item": item.to_string(), "level": l.id() }))
    }).collect();
    let (path, who) = (format!("/agents/{}", t.item), who.to_owned());
    s.call("PATCH", path, Some(json!({ "lets": Value::Array(lets) })), move |s, r, tx| {
        s.agents.telling.remove(&who);
        let again = s.agents.changed.remove(&who);
        if let Err(e) = r {
            s.say(format!("That could not be changed. {}", e.words), None, tx);
            met(s, None);
        } else if again {
            tell(s, &who);
        }
    });
}

/// All of them stop, or go on, on every device.
pub(crate) fn pause(s: &mut App, on: bool) {
    if s.sync.me.as_ref().is_none_or(Me::is_agent) {
        return;
    }
    let any = s.agents.others.iter().any(|a| a.on);
    s.call("PATCH", "/me".into(), Some(json!({ "paused": on })), move |s, r, tx| if let Err(e) = r && any {
        let what = if on { "Agents that aren\u{2019}t on this computer could not be paused" } else { "Agents that aren\u{2019}t on this computer are still paused" };
        s.say_for(format!("{what}. {}", e.words), None, 12.0, tx);
    });
}

/// What the connection says about them.
pub(crate) fn heard(s: &mut App, n: News, tx: &mut Tx) {
    match n {
        News::Ask { id, by, spots, card } => {
            if let Some(a) = read_card(s, id, by, &spots, &card) && s.agents.asks.iter().all(|x| x.id != a.id) {
                super::ask(s, a, tx);
            }
        }
        News::Unask(id) => super::withdraw(s, id as u64, tx),
        News::TooLate => s.say("That came too late. The agent doesn\u{2019}t wait for it any more", None, tx),
        News::Did(d) => did(s, *d),
        _ => {}
    }
}

/// Without a connection nobody would hear the answer. The server shows the card again after that.
pub(crate) fn cut(s: &mut App) {
    s.agents.asks.retain(|a| !matches!(a.answer, To::There(_)));
}

fn did(s: &mut App, d: Did) {
    if let Some(a) = s.agents.others.iter_mut().find(|a| a.id == d.who) {
        a.seen = a.seen.max(Some(d.at));
    }
    let all = &mut s.agents.did;
    all.retain(|x| x.id != d.id);
    let at = all.iter().position(|x| x.at <= d.at).unwrap_or(all.len());
    all.insert(at, d);
    all.truncate(1000);
}

// The card, on its way from the agent to its person.

fn line(l: &ops::Line) -> Value {
    match l {
        ops::Line::Row(a, b) => json!(["row", a.as_str(), b.as_str()]),
        ops::Line::Card(a, from, to, name) => json!(["card", a.as_str(), from.map_or("", Stage::id), to.id(), name.as_str()]),
        ops::Line::Added(a) => json!(["added", a.as_str()]),
        ops::Line::Gone(a) => json!(["gone", a.as_str()]),
        ops::Line::More(n) => json!(["more", *n as i64]),
    }
}

fn read_line(v: &Value) -> Option<ops::Line> {
    let v = v.as_array()?;
    let word = |i: usize| Some(v.get(i)?.as_str()?.to_owned());
    Some(match word(0)?.as_str() {
        "row" => ops::Line::Row(word(1)?, word(2)?),
        "card" => ops::Line::Card(word(1)?, Stage::read(&word(2)?), Stage::read(&word(3)?)?, word(4)?),
        "added" => ops::Line::Added(word(1)?),
        "gone" => ops::Line::Gone(word(1)?),
        "more" => ops::Line::More(v.get(1)?.as_i64()?.max(0) as usize),
        _ => return None,
    })
}

/// What a card can hold. The server takes a little more.
const LARGE: usize = 60_000;

pub fn write_card(tool: &str, p: &ops::Plan) -> String {
    let mut show: Vec<Value> = p.show.iter().map(line).collect();
    loop {
        let v = json!({ "tool": tool, "wants": p.wants.as_str(), "why": p.why.as_str(), "show": Value::Array(show.clone()) });
        let text = rune_json::to_string(&v).unwrap_or_default();
        if text.len() <= LARGE || show.is_empty() {
            return text;
        }
        // Very long. What doesn't fit is counted.
        let left = show.len() * 2 / 3;
        show.truncate(left);
        show.push(line(&ops::Line::More(p.show.len() - left)));
    }
}

/// Where it would be is what the server says, because a yes is for that. The words are the agent's.
fn read_card(s: &App, id: i64, by: i64, spots: &[(i64, i64)], card: &[u8]) -> Option<Ask> {
    let me = s.sync.me.as_ref()?;
    let v = rune_json::parse_owned(std::str::from_utf8(card).ok()?).ok()?;
    let spots: Vec<crate::apps::Place> = spots.iter().map(|(space, item)| (ours(me, *space), Some(*item as u64).filter(|f| *f != 0))).collect();
    Some(Ask {
        id: id as u64, who: self::id(by), tool: acts::get(&wire::text(&v, "tool"))?, wants: wire::text(&v, "wants"), why: wire::text(&v, "why"), place: s.place_words(&spots),
        show: v.get("show").and_then(|x| x.as_array()).unwrap_or_default().iter().filter_map(read_line).collect(), spots, always: false, since: 0.0, answer: To::There(id),
    })
}

pub(crate) fn answer(line: Option<&Wire>, id: i64, yes: bool) {
    if let Some(l) = line {
        l.answer(id, yes);
    }
}
