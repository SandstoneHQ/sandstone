//! Canvas, the app of Sandstone, with nothing but the kit. Everybody who has the same canvas open sees at once what is drawn,
//! and agents can draw on it too.

use sandstone::*;

const HUES: [&str; 6] = ["yellow", "green", "red", "violet", "grey", "blue"];
/// A card, and an area, when they are new.
const CARD: [f32; 2] = [220.0, 84.0];
const AREA: [f32; 2] = [420.0, 280.0];
/// Between pictures that came together.
const GAP: f32 = 20.0;

/// What one step changed: each thing as it was and as it is.
/// Things as they were and as they are then.
type Moves = Vec<(String, Option<Thing>, Option<Thing>)>;

/// What can be undone at once.
enum Step {
    Things(Moves),
    /// The canvas got another name.
    Name(String, String),
}

impl Step {
    fn things(&self) -> &[(String, Option<Thing>, Option<Thing>)] {
        match self { Step::Things(all) => all, Step::Name(..) => &[] }
    }
}

/// What is open beside the page.
#[derive(Clone, Copy, Default, PartialEq)]
enum Panel { #[default] None, Signs, Swap, Notes, Lines, Name }

#[derive(Default)]
struct Page {
    all: Vec<Canvas>,
    now: String,
    things: Vec<Thing>,
    chosen: Vec<String>,
    /// This one is being written on, and in its second line.
    writes: Option<(String, bool)>,
    /// Words that aren't on the canvas yet: how the thing was before.
    unsaved: Option<Thing>,
    /// The last step is what somebody writes in this field, so the next words belong to it.
    goes_on: bool,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The steps of those that were open before.
    past: Vec<(String, Vec<Step>, Vec<Step>)>,
    /// The one that somebody opened last, which may be in another space now.
    last: String,
    pen: bool,
    /// The colors are open, on a phone.
    hues: bool,
    /// An arrow begins here, and the next press says where it goes.
    link: String,
    /// It was let go over nothing: what is made next goes there, and is joined to this one.
    wait: Option<(String, f32, f32)>,
    panel: Panel,
    /// What was copied, and as which words.
    copied: Option<(String, Vec<Thing>, f32)>,
    /// What somebody looks for.
    typed: String,
    notes: Vec<Note>,
    signs: Vec<(String, String)>,
    /// Only those of this group, or of all of them when it is empty.
    group: String,
    groups: Vec<String>,
    /// Why it can't show anything.
    no: String,
}

/// An arrow can go from it and to it.
fn joins(k: &Kind) -> bool {
    matches!(k, Kind::Shape(_) | Kind::Card | Kind::Note(_) | Kind::Picture(_))
}

fn hue(name: &str) -> &str {
    if name == "grey" || name.is_empty() { "soft" } else { name }
}

fn words(t: &Thing, hint: &str) -> Piece {
    if t.words.is_empty() { text(hint).color("soft") } else { text(&t.words) }
}

/// The thing with the size that a hand gave it. A line drawn by hand is drawn as much larger.
fn sized(t: &Thing, s: &sandstone::Sized) -> Thing {
    let mut t = Thing { w: s.w, h: s.h, own: (!matches!(t.is, Kind::Area | Kind::Picture(_) | Kind::Pen(_))).then_some((s.w, s.h)), ..t.clone() };
    if let Kind::Pen(l) = &mut t.is {
        let end = |f: fn(f32, f32) -> f32, k: fn(&(f32, f32)) -> f32, of: &[(f32, f32)]| of.iter().map(k).reduce(f).unwrap_or_default();
        let (x, y, x2, y2) = (end(f32::min, |p| p.0, l), end(f32::min, |p| p.1, l), end(f32::max, |p| p.0, l), end(f32::max, |p| p.1, l));
        let k = (s.w / (x2 - x).max(1.0), s.h / (y2 - y).max(1.0));
        for p in l { *p = (s.x + (p.0 - x) * k.0, s.y + (p.1 - y) * k.1) }
    }
    (t.x, t.y) = (s.x, s.y);
    t
}

/// One thing as it lies on the page. `writes` says that it is being written on, and in which line.
fn draw(t: &Thing, writes: Option<bool>, alone: bool) -> Piece {
    let first = |hint: &str| field(&format!("words {}", t.id), hint).value(&t.words).live().focus().plain();
    let p = match &t.is {
        Kind::Card => {
            let c = if writes.is_some() { first("Write something").lines(99).size(16.0) } else { words(t, "Write something").size(16.0).wrap() };
            let c = column([c]).pads(12.0, 14.0).radius(10.0).lifted().sizes_from(80.0, 44.0);
            if t.hue == "grey" || t.hue.is_empty() { c.fill("paper").border("line") } else { c.fill(&format!("{} 22%", t.hue)) }
        }
        Kind::Shape(s) => {
            // A taller box has room for more of its name, and all of it stands in the middle.
            let lines = (((t.h - if t.more.is_empty() { 16.0 } else { 36.0 }) / 21.0) as u32).clamp(1, 12);
            let second = |on: bool| if on { Some(field(&format!("more {}", t.id), "Add a line").value(&t.more).live().focus().plain().size(13.0).on("write end")) } else if t.more.is_empty() { alone.then(|| small("Add a line")) } else { Some(small(&t.more).lines(1)) };
            let name = if writes == Some(false) { first("Name").tabs().size(15.0).weight(600).on("write end") } else { words(t, "Name").size(15.0).weight(600).lines(lines) };
            row([sign(s), column([name].into_iter().chain(second(writes == Some(true)))).grow(1.0)]).gap(13.0).across("center").pads(4.0, 14.0).radius(12.0).fill("paper").border("line").lifted().sizes_from(96.0, if t.more.is_empty() { 44.0 } else { 56.0 })
        }
        Kind::Area => column([if writes.is_some() { first("Area name").weight(600).on("write end").width(240.0) } else { words(t, "Area").weight(600).lines(1) }]).pads(12.0, 20.0).radius(16.0).fill(&format!("{} 7%", hue(&t.hue))).border(&format!("{} 38%", hue(&t.hue))).behind().sizes_from(160.0, 110.0),
        Kind::Note(id) => {
            let title = if id.is_empty() { "A note you can\u{2019}t open here" } else if t.words.is_empty() { "Untitled" } else { &t.words };
            let under = if t.gone { "In the Trash" } else { &t.more };
            // The picture has what the words leave.
            let cover_h = t.h - 92.0;
            let pictured = t.picture && cover_h > 40.0;
            let lines = if pictured { 2 } else { (((t.h - 48.0) / 19.0) as u32).clamp(1, 30) };
            let words = column([text(title).weight(600).lines(1), small(under).lines(lines)]).gap(2.0).pads(12.0, 14.0).when(id.is_empty() || t.gone, |p| p.faint(0.6));
            column(pictured.then(|| cover(id).height(cover_h)).into_iter().chain([words])).radius(8.0).fill("paper").border("line").lifted().sizes_from(140.0, 56.0)
        }
        Kind::Picture(file) => picture(file).label(if t.words.is_empty() { "Picture" } else { &t.words }).radius(8.0).sizes_from(24.0, 24.0).keeps(),
        Kind::Pen(l) => return ink(l).key(&t.id).moves().sizes_from(8.0, 8.0),
        Kind::Arrow { from, to, dash, both } => return wire(&t.id, from, to).says(&t.words).when(*dash, Piece::dash).when(*both, Piece::both),
    };
    p.key(&t.id).at(t.x, t.y).width(t.w).height(t.h).moves()
}

impl Page {
    fn read(&mut self, app: &mut App) {
        self.no.clear();
        let all = match app.canvases() { Ok(all) => all, Err(why) => { self.no = why; return } };
        let is = |id: &str| all.iter().any(|c| c.id == id);
        // Another space, or somebody removed it.
        if !is(&self.now) {
            let to = if is(&self.last) { self.last.clone() } else { all.first().map(|c| c.id.clone()).unwrap_or_default() };
            if to != self.now { self.turn(&to, app) }
        }
        self.all = all;
        let mut new = if self.now.is_empty() { Vec::new() } else { app.things(&self.now).unwrap_or_default() };
        // Words that somebody is writing stay as they are here.
        if let Some(t) = self.unsaved.as_ref().and_then(|u| self.at(&u.id)).cloned() && let Some(x) = new.iter_mut().find(|x| x.id == t.id) { *x = t }
        self.things = new;
        let things = &self.things;
        self.chosen.retain(|id| things.iter().any(|t| t.id == *id));
        if self.writes.as_ref().is_some_and(|w| self.at(&w.0).is_none()) { self.writes = None }
    }

    fn at(&self, id: &str) -> Option<&Thing> {
        self.things.iter().find(|t| t.id == id)
    }

    fn locked(&self) -> bool {
        self.all.iter().find(|c| c.id == self.now).is_some_and(|c| c.reads)
    }

    fn put(&mut self, new: Vec<(String, Option<Thing>)>, app: &mut App) -> Option<Moves> {
        let put: Vec<Thing> = new.iter().filter_map(|n| n.1.clone()).collect();
        let gone: Vec<String> = new.iter().filter(|n| n.1.is_none()).map(|n| n.0.clone()).collect();
        // Somebody else may have taken one off while it was moved here. It stays off. What undo brings back isn't among these.
        let known: Vec<String> = put.iter().flat_map(|t| if let Kind::Arrow { from, to, .. } = &t.is { vec![&t.id, from, to] } else { vec![&t.id] }).filter(|id| self.at(id).is_some()).cloned().collect();
        let ids = match app.put_known(&self.now, &put, &gone, &known) { Ok(ids) => ids, Err(why) => { app.say(&why); self.read(app); return None } };
        let (mut step, mut ids) = (Moves::new(), ids.into_iter());
        for (id, t) in new {
            let (id, t) = match t {
                Some(mut t) => match ids.next() {
                    Some(now) if now.is_empty() => { self.things.retain(|x| x.id != id); continue }
                    now => { t.id = now.unwrap_or(id); (t.id.clone(), Some(t)) }
                },
                None => (id, None),
            };
            let at = self.things.iter().position(|x| x.id == id);
            step.push((id, at.map(|i| self.things[i].clone()), t.clone()));
            match (at, t) {
                (Some(i), Some(t)) => self.things[i] = t,
                (None, Some(t)) => self.things.push(t),
                (Some(i), None) => drop(self.things.remove(i)),
                (None, None) => {}
            }
        }
        Some(step)
    }

    /// One step that can be undone.
    fn change(&mut self, new: Vec<(String, Option<Thing>)>, app: &mut App) -> Vec<String> {
        self.settle(app);
        let new: Vec<_> = new.into_iter().filter(|(id, t)| t.is_none() || self.at(id) != t.as_ref()).collect();
        if new.is_empty() { return Vec::new() }
        let Some(step) = self.put(new, app) else { return Vec::new() };
        let ids = step.iter().map(|s| s.0.clone()).collect();
        self.kept(Step::Things(step));
        ids
    }

    fn called(&self) -> &str { self.all.iter().find(|c| c.id == self.now).map_or("", |c| &c.name) }

    fn kept(&mut self, step: Step) {
        self.undo.push(step);
        if self.undo.len() > 100 { self.undo.remove(0); }
        self.redo.clear();
        self.goes_on = false;
    }

    /// Words that were written go on the canvas once somebody stops for a moment, and not with every letter.
    fn settle(&mut self, app: &mut App) {
        let Some(was) = self.unsaved.take() else { return };
        let Some(now) = self.at(&was.id).cloned().filter(|t| *t != was) else { return };
        if self.put(vec![(now.id.clone(), Some(now.clone()))], app).is_none() { return }
        match self.undo.last_mut() {
            Some(Step::Things(s)) if self.goes_on && s.len() == 1 && s[0].0 == now.id => s[0].2 = Some(now),
            _ => self.kept(Step::Things(vec![(was.id.clone(), Some(was), Some(now))])),
        }
        self.goes_on = self.writes.is_some();
    }

    fn step(&mut self, back: bool, app: &mut App) {
        self.settle(app);
        self.goes_on = false;
        let Some(step) = (if back { self.undo.pop() } else { self.redo.pop() }) else { return app.say(if back { "Nothing to undo" } else { "Nothing to redo" }) };
        if let Step::Name(was, now) = &step {
            let (from, to) = if back { (now, was) } else { (was, now) };
            // Somebody else may have named it a moment ago.
            let at = self.now.clone();
            self.read(app);
            if self.now != at { return app.say("Somebody else removed that") }
            if self.called() != from { return app.say("The canvas has another name since") }
            if let Err(why) = app.rename_canvas(&self.now, to) { return app.say(&why) }
            self.read(app);
            if back { self.redo.push(step) } else { self.undo.push(step) }
            return;
        }
        // Arrows last, so that what they join is there.
        // What was only changed then, and somebody else took off since, doesn't come back with that.
        let mut new: Vec<_> = step.things().iter().filter(|s| s.1.is_none() || s.2.is_none() || self.at(&s.0).is_some()).map(|s| (s.0.clone(), if back { s.1.clone() } else { s.2.clone() })).collect();
        if new.is_empty() { return app.say("Somebody else removed that") }
        new.sort_by_key(|n| n.1.as_ref().is_some_and(|t| matches!(t.is, Kind::Arrow { .. })));
        if self.put(new, app).is_none() { return }
        if back { self.redo.push(step) } else { self.undo.push(step) }
    }

    /// This canvas is there instead of the one that was, and what was done on each can still be undone.
    fn turn(&mut self, id: &str, app: &mut App) {
        self.settle(app);
        self.goes_on = false;
        let mut past = std::mem::take(&mut self.past);
        past.retain(|p| p.0 != self.now);
        if !self.now.is_empty() { past.push((self.now.clone(), std::mem::take(&mut self.undo), std::mem::take(&mut self.redo))) }
        let (undo, redo) = past.iter().position(|p| p.0 == id).map(|i| past.remove(i)).map(|p| (p.1, p.2)).unwrap_or_default();
        if past.len() > 20 { past.remove(0); }
        *self = Page { all: std::mem::take(&mut self.all), copied: self.copied.take(), last: std::mem::take(&mut self.last), now: id.into(), past, undo, redo, ..Page::default() };
    }

    fn open(&mut self, id: &str, app: &mut App) {
        if id != self.now { self.turn(id, app) }
        self.last = id.into();
        app.save("now", id);
        self.read(app);
    }

    fn new_one(&mut self, app: &mut App) {
        let name = if self.all.is_empty() { "First canvas".to_owned() } else { format!("Canvas {}", self.all.len() + 1) };
        // Beside the one that is open.
        let space = self.all.iter().find(|c| c.id == self.now).map(|c| c.space.clone()).unwrap_or_default();
        match app.new_canvas(&name, &space) { Ok(id) => self.open(&id, app), Err(why) => app.say(&why) }
    }

    /// The first change makes the first canvas. What is open beside it stays.
    fn begin(&mut self, app: &mut App) {
        if !self.now.is_empty() { return }
        let (panel, typed) = (self.panel, std::mem::take(&mut self.typed));
        let (notes, signs) = (std::mem::take(&mut self.notes), std::mem::take(&mut self.signs));
        self.new_one(app);
        (self.panel, self.typed, self.notes, self.signs) = (panel, typed, notes, signs);
    }

    /// Below everything, or where somebody pressed.
    fn spot(&self) -> (f32, f32) {
        let low = self.things.iter().map(|t| t.y + t.h).fold(f32::NEG_INFINITY, f32::max);
        let left = self.things.iter().filter(|t| !matches!(t.is, Kind::Arrow { .. })).map(|t| t.x).fold(f32::INFINITY, f32::min);
        if let Some((_, x, y)) = &self.wait { return (*x, *y) }
        // Beside the one that is chosen, as somebody goes on from there.
        if let Some(t) = self.one().filter(|t| joins(&t.is)) {
            let mut at = (t.x + t.w + 90.0, t.y);
            let taken = |x: f32, y: f32| self.things.iter().any(|t| joins(&t.is) && x < t.x + t.w + 10.0 && x + 190.0 > t.x && y < t.y + t.h + 10.0 && y + 64.0 > t.y);
            while taken(at.0, at.1) { at.1 += 88.0 }
            return at;
        }
        if low.is_finite() && left.is_finite() { (left, low + 24.0) } else { (0.0, 0.0) }
    }

    fn add(&mut self, is: Kind, said: &str, at: Option<(f32, f32)>, app: &mut App) {
        self.begin(app);
        let (x, y) = at.unwrap_or_else(|| self.spot());
        let [w, h] = match is { Kind::Card => CARD, Kind::Area => AREA, Kind::Shape(_) => [190.0, 64.0], _ => [250.0, 96.0] };
        let hue = match is { Kind::Card => "yellow", Kind::Area => "blue", _ => "" };
        let write = matches!(is, Kind::Card | Kind::Area) && said.is_empty();
        // A shape goes on from the one before, unless somebody said where.
        let from = self.wait.take().map(|w| w.0).or_else(|| if at.is_none() && matches!(is, Kind::Shape(_)) { self.one().filter(|t| matches!(t.is, Kind::Shape(_))).map(|t| t.id.clone()) } else { None });
        let new = self.change(vec![(String::new(), Some(Thing { is, words: said.into(), hue: hue.into(), x, y, w, h, ..Thing::default() }))], app);
        if let [id] = &new[..] {
            if let Some(from) = from { self.join(&from, id, app) }
            self.chosen = new.clone();
            if write { self.write(&id.clone(), false, app) }
        }
    }

    /// Pictures beside each other, with the middle of all of them here. None is larger than it is, or than fits in sight.
    fn lay(&mut self, all: &[Photo], (x, y): (f32, f32), app: &mut App) {
        self.begin(app);
        let most = if app.phone() { 280.0 } else { 480.0 };
        let sizes: Vec<(f32, f32)> = all.iter().map(|p| {
            let (w, h) = (p.w.max(1) as f32, p.h.max(1) as f32);
            let k = (most / w.max(h)).min(1.0);
            ((w * k).round().max(24.0), (h * k).round().max(24.0))
        }).collect();
        let wide = sizes.iter().map(|s| s.0 + GAP).sum::<f32>() - GAP;
        let (mut x, mut y) = ((x - wide / 2.0).round(), y);
        // Pasted twice, the second doesn't hide the first.
        while self.things.iter().any(|t| matches!(t.is, Kind::Picture(_)) && (t.x - x).abs() < 4.0 && (t.y + t.h / 2.0 - y).abs() < 4.0) { (x, y) = (x + 24.0, y + 24.0) }
        let new = all.iter().zip(sizes).map(|(p, (w, h))| {
            let t = Thing { is: Kind::Picture(p.file.clone()), words: p.name.clone(), x, y: (y - h / 2.0).round(), w, h, ..Thing::default() };
            x += w + GAP;
            (String::new(), Some(t))
        }).collect();
        self.chosen = self.change(new, app);
        self.panel = Panel::None;
    }

    /// An arrow from one to another, once. Made with a new thing it is the same step.
    fn join(&mut self, from: &str, to: &str, app: &mut App) {
        if self.things.iter().any(|t| matches!(&t.is, Kind::Arrow { from: a, to: b, .. } if a == from && b == to)) { return }
        let last = self.undo.len();
        self.change(vec![(String::new(), Some(Thing { is: Kind::Arrow { from: from.into(), to: to.into(), dash: false, both: false }, ..Thing::default() }))], app);
        let new = self.undo.last().is_some_and(|s| s.things().len() == 1) && last > 0 && self.undo.len() == last + 1 && self.undo[last - 1].things().iter().any(|s| s.0 == to && s.1.is_none());
        if new && let Some(Step::Things(s)) = self.undo.pop() && let Some(Step::Things(to)) = self.undo.last_mut() { to.extend(s) }
    }

    fn raise(&mut self, front: bool, app: &mut App) {
        self.settle(app);
        if self.chosen.is_empty() { return }
        if let Err(why) = app.raise(&self.now, &self.chosen, front) { app.say(&why) }
        self.read(app);
    }

    /// Somebody begins to write on it.
    fn write(&mut self, id: &str, second: bool, app: &mut App) {
        self.settle(app);
        self.goes_on = false;
        if self.at(id).is_some() { self.writes = Some((id.into(), second)) }
    }

    fn one(&self) -> Option<&Thing> {
        if let [id] = &self.chosen[..] { self.at(id) } else { None }
    }

    /// Each of the chosen, changed.
    fn each(&mut self, f: impl Fn(&mut Thing), app: &mut App) {
        let new = self.things.iter().filter(|t| self.chosen.contains(&t.id)).map(|t| { let mut t = t.clone(); f(&mut t); (t.id.clone(), Some(t)) }).collect();
        self.change(new, app);
    }

    /// As large as what is in them needs. An area has no usual size.
    fn usual(&mut self, ids: &[String], app: &mut App) {
        let new = self.things.iter().filter(|t| ids.contains(&t.id) && t.own.is_some()).map(|t| (t.id.clone(), Some(Thing { own: None, w: if t.is == Kind::Card { CARD[0] } else { t.w }, ..t.clone() }))).collect();
        self.change(new, app);
        self.read(app);
    }

    fn remove(&mut self, ids: &[String], app: &mut App) {
        // Arrows go with what they join.
        let gone = |t: &&Thing| ids.contains(&t.id) || matches!(&t.is, Kind::Arrow { from, to, .. } if ids.contains(from) || ids.contains(to));
        let new = self.things.iter().filter(gone).map(|t| (t.id.clone(), None)).collect();
        self.writes = None;
        self.change(new, app);
        self.chosen.clear();
    }

    /// What is chosen, with the arrows between.
    fn picked(&self) -> Vec<Thing> {
        self.things.iter().filter(|t| match &t.is { Kind::Arrow { from, to, .. } => self.chosen.contains(from) && self.chosen.contains(to), _ => self.chosen.contains(&t.id) }).cloned().collect()
    }

    /// The same again as new things. Those that are joined come first, because an arrow needs the ids of both.
    fn again(&mut self, of: &[Thing], by: f32, app: &mut App) {
        self.settle(app);
        let (arrows, solid): (Vec<_>, Vec<_>) = of.iter().partition(|t| matches!(t.is, Kind::Arrow { .. }));
        let new = solid.iter().map(|t| { let mut t = (*t).clone(); t.move_to(t.x + by, t.y + by); t.id.clear(); (String::new(), Some(t)) }).collect();
        let Some(mut step) = self.put(new, app) else { return };
        let to = |id: &str| solid.iter().position(|t| t.id == id).map(|i| step[i].0.clone());
        let new = arrows.iter().filter_map(|t| {
            let Kind::Arrow { from, to: end, dash, both } = &t.is else { return None };
            Some((String::new(), Some(Thing { id: String::new(), is: Kind::Arrow { from: to(from)?, to: to(end)?, dash: *dash, both: *both }, ..(*t).clone() })))
        }).collect::<Vec<_>>();
        self.chosen = step.iter().map(|s| s.0.clone()).collect();
        if !new.is_empty() { step.extend(self.put(new, app).unwrap_or_default()) }
        self.kept(Step::Things(step));
    }

    /// What is chosen as lines of text, for everywhere else.
    fn text(&self, of: &[Thing]) -> String {
        let name = |id: &str| of.iter().find(|t| t.id == id).map(|t| if t.words.is_empty() { "Untitled" } else { t.words.lines().next().unwrap_or_default() }).unwrap_or_default();
        let joined = |id: &str| of.iter().any(|t| matches!(&t.is, Kind::Arrow { from, to, .. } if from == id || to == id));
        of.iter().filter_map(|t| match &t.is {
            Kind::Arrow { from, to, dash, both } => {
                let says = if t.words.is_empty() { String::new() } else { format!(": {}", t.words) };
                Some(format!("{} {} {}{says}", name(from), if *both { "<->" } else if *dash { "-->" } else { "->" }, name(to)))
            }
            _ if joined(&t.id) || t.words.is_empty() => None,
            _ => Some(t.words.clone()),
        }).collect::<Vec<_>>().join("\n")
    }

    fn lines(&mut self, text: &str, app: &mut App) {
        self.settle(app);
        self.begin(app);
        if let Err(why) = app.put_text(&self.now, text) { return app.say(&why) }
        let had: Vec<String> = self.things.iter().map(|t| t.id.clone()).collect();
        self.read(app);
        let step: Moves = self.things.iter().filter(|t| !had.contains(&t.id)).map(|t| (t.id.clone(), None, Some(t.clone()))).collect();
        self.kept(Step::Things(step));
        self.panel = Panel::None;
    }

    /// What is open at the right: shapes, notes, or lines to write.
    fn panel(&self, height: f32) -> Option<Piece> {
        let head = |p: Piece| row([p.grow(1.0), tool("x", "").label("Close").on("close")]).gap(4.0).across("center");
        let find = |hint: &str| head(field("find", hint).live().focus().on("first"));
        let of: Vec<Piece> = match self.panel {
            Panel::None | Panel::Name => return None,
            Panel::Signs | Panel::Swap => {
                let mut used: Vec<&(String, String)> = Vec::new();
                for t in &self.things { if let Kind::Shape(k) = &t.is && let Some(s) = self.signs.iter().find(|s| s.0 == *k) && !used.contains(&s) && used.len() < 9 { used.push(s) } }
                let tile = |place: &str, (k, n): &(String, String)| column([sign(k).size(26.0), text(n).size(13.0).lines(1)]).gap(8.0).across("center").align("center").width(84.0).grow(1.0).height(78.0).radius(8.0).label(n).key(format!("{place} {k}")).on(format!("sign {k}"));
                // The empty ones at the end keep the last line at the left, in columns with the others.
                let grid = |place: &str, all: Vec<&(String, String)>| row(all.into_iter().map(|s| tile(place, s)).chain((0..6).map(|_| row([]).width(84.0).grow(1.0).height(0.0))).collect::<Vec<_>>()).gap(4.0).wrap();
                let all = if self.signs.is_empty() { vec![small(format!("Nothing called \u{201c}{}\u{201d}", self.typed)).wrap(), button("Add it as a plain box").on("first")] } else if used.is_empty() || !self.typed.is_empty() { vec![grid("shape", self.signs.iter().collect())] } else { vec![small("On this canvas"), grid("used", used), small("All"), grid("shape", self.signs.iter().collect())] };
                let most = (self.signs.len() >= 240).then(|| small("There are more. Search to find them.").wrap());
                let all = all.into_iter().chain(most).collect::<Vec<_>>();
                let of = menu("group", if self.group.is_empty() { "All groups" } else { &self.group }, std::iter::once(tool("", "All groups").picked(self.group.is_empty()).key("group ").on("group ").closes()).chain(self.groups.iter().map(|g| tool("", g).picked(self.group == *g).key(format!("group {g}")).on(format!("group {g}")).closes())));
                vec![find("Find a shape, icon or logo"), row([of]), column(all).gap(10.0).grow(1.0).scroll()]
            }
            Panel::Notes => vec![find("Find a note"), column(self.notes.iter().map(|n| row([icon("file"), text(if n.title.is_empty() { "Untitled" } else { &n.title }).size(14.0).lines(1)]).gap(10.0).across("center").pads(9.0, 8.0).radius(8.0).key(format!("note {}", n.id)).on(format!("note {}", n.id)))).grow(1.0).scroll()],
            Panel::Lines => vec![head(text("Add from text").weight(650)), field("lines", "Phone app -> API\nAPI -> PostgreSQL: saves\nWorker --> Email: once a day").lines(((height * 0.62 - 156.0) / 21.0).clamp(3.0, 10.0) as u32).focus().on("draw it"), small("One line for each arrow. A name in [brackets] is an area around the lines under it.").wrap(), button("Add").strong().on("draw it")],
        };
        Some(float("right", of).label(match self.panel { Panel::Notes => "Notes", Panel::Lines => "Add from text", _ => "Shapes" }))
    }

    fn find(&mut self, app: &App) {
        self.typed = app.field("find").trim().to_owned();
        let w = self.typed.to_lowercase();
        match self.panel {
            Panel::Signs | Panel::Swap => {
                if self.groups.is_empty() { self.groups = app.sign_groups() }
                self.signs = app.signs_in(&self.group, &w);
            }
            Panel::Notes => self.notes = app.notes(&Find { words: w, most: 60, ..Find::default() }).unwrap_or_default(),
            _ => {}
        }
    }

    fn show(&mut self, p: Panel, app: &mut App) {
        self.panel = if self.panel == p { Panel::None } else { p };
        app.set_field("find", "");
        self.find(app);
    }

    /// What can be done with what is chosen.
    fn over(&self, phone: bool) -> Piece {
        let sign = |icon: &str, label: &str, on: &str| tool(icon, "").label(label).key(on).on(on);
        let of: Vec<&Thing> = self.chosen.iter().filter_map(|id| self.at(id)).collect();
        let all = |f: fn(&Kind) -> bool| of.iter().all(|t| f(&t.is));
        let mut b = Vec::new();
        if all(|k| matches!(k, Kind::Card | Kind::Area)) {
            // A phone has no room for all of them beside the rest.
            if phone && !self.hues {
                b.push(tool("dot", "").color(hue(&of[0].hue)).label("Color").key("hues").on("hues"));
            } else { b.extend(HUES.iter().map(|h| tool("dot", "").color(hue(h)).label(format!("{}{}", h[..1].to_uppercase(), &h[1..])).picked(of.iter().all(|t| t.hue == *h)).key(format!("hue {h}")).on(format!("hue {h}")))) }
            if phone && self.hues { return float("chosen", b) }
            b.push(rule());
        }
        if let [t] = of[..] {
            match &t.is {
                Kind::Arrow { dash, both, .. } => b.extend([field(&format!("label {}", t.id), "Label").value(&t.words).live().width(150.0), sign("dash", "Dashed", "dash").picked(*dash), sign("swap", "Both ways", "both").picked(*both), sign("right", "Turn it round", "turn")]),
                Kind::Shape(_) => b.push(tool("shapes", "Change shape").key("swap").on("swap")),
                Kind::Note(id) if !id.is_empty() && !t.gone => b.push(tool("file", "Open").key("read").on("read")),
                _ => {}
            }
            if joins(&t.is) { b.push(sign("arrowto", "Connect", "link")) }
        }
        if of.iter().any(|t| t.own.is_some()) { b.push(sign("fit", "Usual size", "usual")) }
        if !all(|k| matches!(k, Kind::Arrow { .. })) { b.push(sign("copy", "Duplicate", "double")) }
        b.push(sign("trash", "Remove", "remove"));
        float("chosen", b)
    }

    /// The name of the canvas, which leads to the others.
    fn name(&self) -> Piece {
        let now = self.all.iter().find(|c| c.id == self.now);
        if self.panel == Panel::Name && let Some(c) = now { return field("name", "Name of the canvas").value(&c.name).focus().width(220.0).on("named") }
        let mut spaces: Vec<&str> = Vec::new();
        for c in &self.all { if !spaces.contains(&c.space.as_str()) { spaces.push(&c.space) } }
        // Those in no folder first, then each folder with its own.
        let mut places: Vec<(&str, &str)> = Vec::new();
        for s in &spaces {
            places.push((s, ""));
            for c in self.all.iter().filter(|c| c.space == *s) { if !places.contains(&(s, &c.folder)) { places.push((s, &c.folder)) } }
        }
        places.retain(|p| self.all.iter().any(|c| (c.space.as_str(), c.folder.as_str()) == *p));
        let mut m = Vec::new();
        for (s, f) in &places {
            match (spaces.len() > 1, f.is_empty()) {
                (true, true) => m.push(text(*s)),
                (true, false) => m.push(text(format!("{s} / {f}"))),
                (false, false) => m.push(text(*f)),
                (false, true) => {}
            }
            m.extend(self.all.iter().filter(|c| c.space == *s && c.folder == *f).map(|c| tool("canvas", &c.name).picked(c.id == self.now).key(format!("at {}", c.id)).on(format!("at {}", c.id)).closes()));
        }
        if !m.is_empty() { m.push(rule()) }
        m.push(tool("plus", "New canvas").on("new").closes());
        if let Some(c) = now {
            if !c.reads { m.extend([tool("pen", "Rename this one").on("rename").closes(), tool("list", "Add from text").on("text").closes()]) }
            if !c.reads { m.push(tool("folder", "Move to folder").on("carry").closes()) }
            m.push(tool("copy", "Copy as text").on("lines").closes());
            if !c.reads { m.extend([rule(), tool("trash", "Remove this canvas").color("bad").on("drop").closes()]) }
        }
        menu("canvases", now.map_or("First canvas", |c| c.name.as_str()), m).label("Choose a canvas")
    }

    /// One of the tools, or the command with the same name.
    fn does(&mut self, what: &str, app: &mut App) {
        match what {
            "card" => self.add(Kind::Card, "", None, app),
            "area" => self.add(Kind::Area, "", None, app),
            "shape" => self.show(Panel::Signs, app),
            "note" => self.show(Panel::Notes, app),
            "picture" => if let Err(why) = app.choose_pictures() { app.say(&why) },
            "text" => self.show(Panel::Lines, app),
            "pen" => self.pen = !self.pen,
            "move" => self.pen = false,
            "link" => if let Some(t) = self.one().filter(|t| joins(&t.is)) { self.link = t.id.clone() },
            "front" => self.raise(true, app),
            "back" => self.raise(false, app),
            _ => {}
        }
    }
}

impl Plugin for Page {
    fn start(app: &mut App) -> Page {
        let now: String = app.load("now").str().into();
        let mut c = Page { last: now.clone(), now, ..Page::default() };
        c.read(app);
        c
    }

    fn draw(&self, app: &App) -> Piece {
        if !self.no.is_empty() {
            return column([title("Canvas"), text("It may not see your canvases. Allow it, and choose a whole space, in the settings of this plugin.").wrap()]).gap(10.0);
        }
        let locked = self.locked();
        let on = |t: &Thing| self.writes.as_ref().filter(|w| w.0 == t.id).map(|w| w.1);
        let name = self.all.iter().find(|c| c.id == self.now).map_or("Canvas", |c| &c.name);
        let mut over = vec![bar([self.name()])];
        if !locked {
            if self.things.is_empty() { over.push(float("middle", [text("Nothing on this canvas yet").size(17.0).weight(700), row([button("Add a shape").strong().on("shape"), button("Add from text").on("text")]).gap(8.0)])) }
            let one = |icon: &str, words: &str, on: &str| tool(icon, words).label(words).key(format!("tool {on}")).on(on);
            let back = |icon: &str, label: &str, on: &str, some: bool| tool(icon, "").label(label).key(on).on(on).faint(if some { 1.0 } else { 0.35 });
            let (phone, draw) = (app.phone(), one("pen", "Draw", "pen").picked(self.pen));
            let undo = back("undo", "Undo", "undo", !self.undo.is_empty() || self.unsaved.is_some());
            let add = [rule(), one("shapes", "Shape", "shape").picked(matches!(self.panel, Panel::Signs)), one("sticky", "Card", "card"), one("file", "Note", "note").picked(self.panel == Panel::Notes), one("pic", "Picture", "picture"), one("area", "Area", "area"), rule()];
            // A phone has little room, and the page moves whenever nobody draws.
            let first = if phone { vec![draw] } else { vec![one("hand", "Move", "move").picked(!self.pen), draw] };
            let last = if phone { vec![undo] } else { vec![undo, back("redo", "Redo", "redo", !self.redo.is_empty())] };
            over.push(float("bottom", first.into_iter().chain(add).chain(last).chain([rule()])));
            if !self.link.is_empty() { over.push(float("top", [text(if app.phone() { "Tap what to connect it to" } else { "Click what to connect it to. Esc to stop" }).size(14.0)])) }
            else if !self.chosen.is_empty() && self.writes.is_none() { over.push(self.over(app.phone())) }
            over.extend(self.panel(app.height()));
        } else { over.push(float("bottom", [small("You can only look at this one").lines(1), rule()])) }
        let alone = |t: &Thing| !locked && self.chosen.len() == 1 && self.chosen[0] == t.id;
        stage("page", self.things.iter().map(|t| { let (w, a) = (on(t), alone(t)); keep(&t.id, (t, w, a), || draw(t, w, a)) }).chain(over))
            .canvas(&self.now).chosen(&self.chosen).linking(&self.link).when(!locked, |p| p.joins().pictures()).when(self.pen && !locked, |p| p.pen()).label(name)
    }

    fn event(&mut self, e: Event, app: &mut App) {
        let locked = self.locked();
        match e {
            Event::Press(p) => {
                let (what, of) = p.split_once(' ').unwrap_or((p, ""));
                match what {
                    "at" => return self.open(of, app),
                    "new" => return self.new_one(app),
                    "read" => { if let Some(Kind::Note(id)) = self.one().map(|t| t.is.clone()) && let Err(why) = app.open_note(&id) { app.say(&why) } return }
                    "close" => { self.panel = Panel::None; self.wait = None }
                    "lines" => { self.settle(app); let t = self.text(&self.things); match app.copy(&t) { Ok(()) => app.say("Copied as text"), Err(why) => app.say(&why) } return }
                    _ => {}
                }
                if locked { return }
                match what {
                    "card" | "area" | "shape" | "picture" | "text" | "pen" | "move" | "link" => self.does(what, app),
                    "note" if of.is_empty() => self.does(what, app),
                    "swap" => self.show(Panel::Swap, app),
                    "rename" => self.panel = Panel::Name,
                    "named" => {
                        let name = app.field("name").trim().to_owned();
                        self.panel = Panel::None;
                        let was = self.called().to_owned();
                        if !name.is_empty() && name != was {
                            self.settle(app);
                            match app.rename_canvas(&self.now, &name) { Ok(()) => self.kept(Step::Name(was, name)), Err(why) => app.say(&why) }
                        }
                        self.read(app);
                    }
                    "carry" => if let Err(why) = app.move_canvas(&self.now) { app.say(&why) },
                    "drop" => {
                        self.settle(app);
                        let now = self.now.clone();
                        match app.drop_canvas(&now) { Ok(()) => self.read(app), Err(why) => app.say(&why) }
                    }
                    "write" => { self.settle(app); self.writes = None }
                    // Return in the field takes the first that was found.
                    "first" if self.panel == Panel::Notes => if let Some(id) = self.notes.first().map(|n| n.id.clone()) { self.event(Event::Press(&format!("note {id}")), app) },
                    "first" if self.typed.is_empty() => {}
                    "first" => {
                        let (typed, key) = (self.typed.clone(), self.signs.first().map(|s| s.0.clone()));
                        match key { Some(k) => self.event(Event::Press(&format!("sign {k}")), app), None => self.add(Kind::Shape("service".into()), &typed, None, app) }
                        // The next one can be typed at once.
                        app.set_field("find", "");
                        self.find(app);
                    }
                    "sign" if self.panel == Panel::Swap => { self.each(|t| if let Kind::Shape(s) = &mut t.is { *s = of.into() }, app); self.panel = Panel::None }
                    "sign" => {
                        let name = self.signs.iter().find(|s| s.0 == of).map(|s| s.1.clone()).unwrap_or_default();
                        self.add(Kind::Shape(of.into()), &name, None, app);
                    }
                    "note" => {
                        let title = self.notes.iter().find(|n| n.id == of).map(|n| n.title.clone()).unwrap_or_default();
                        self.add(Kind::Note(of.into()), &title, None, app);
                    }
                    "draw it" | "draw" => { let t = app.field("lines").to_owned(); self.lines(&t, app); app.set_field("lines", "") }
                    "group" => { self.group = of.into(); self.find(app); let _ = app.focus("find"); }
                    "hues" => self.hues = true,
                    "hue" => { self.hues = false; self.each(|t| t.hue = of.into(), app) }
                    "dash" => self.each(|t| if let Kind::Arrow { dash, .. } = &mut t.is { *dash = !*dash }, app),
                    "both" => self.each(|t| if let Kind::Arrow { both, .. } = &mut t.is { *both = !*both }, app),
                    "turn" => self.each(|t| if let Kind::Arrow { from, to, .. } = &mut t.is { std::mem::swap(from, to) }, app),
                    "usual" => { let ids = self.chosen.clone(); self.usual(&ids, app) }
                    "double" => { let of = self.picked(); self.again(&of, 30.0, app) }
                    "remove" => { let ids = self.chosen.clone(); self.remove(&ids, app) }
                    "undo" => self.step(true, app),
                    "redo" => self.step(false, app),
                    _ => {}
                }
            }
            Event::Command("new") => self.new_one(app),
            Event::Command(c) => if !locked { self.does(c, app) },
            Event::Show(id) => { self.read(app); if self.all.iter().any(|c| c.id == id) { self.open(id, app) } }
            Event::Chosen(keys) => {
                self.settle(app);
                self.hues = false;
                self.chosen = keys.to_vec();
                if self.writes.as_ref().is_some_and(|w| !keys.contains(&w.0)) { self.writes = None }
            }
            Event::Copy(_) | Event::Cut(_) => {
                self.settle(app);
                let of = self.picked();
                let words = self.text(&of);
                if let Err(why) = app.copy(&words) { return app.say(&why) }
                self.copied = Some((words, of, 0.0));
                if let (Event::Cut(keys), false) = (e, locked) { self.remove(keys, app) }
            }
            Event::Changed | Event::Open => self.read(app),
            Event::Time | Event::Closed => self.settle(app),
            Event::Write("find") => self.find(app),
            _ if locked => {}
            Event::Place { x, y } => self.add(Kind::Card, "", Some((x, y)), app),
            Event::Enter(key) => match self.at(key).map(|t| t.is.clone()) {
                Some(Kind::Note(id)) if !id.is_empty() => if let Err(why) = app.open_note(&id) { app.say(&why) },
                Some(Kind::Note(_) | Kind::Picture(_) | Kind::Pen(_) | Kind::Arrow { .. }) | None => {}
                _ => self.write(key, false, app),
            },
            Event::Moved(all) => {
                let new = all.iter().filter_map(|m| self.at(&m.key).map(|t| { let mut t = t.clone(); t.move_to(m.x, m.y); (t.id.clone(), Some(t)) })).collect();
                self.change(new, app);
            }
            Event::Sized(all) => {
                let new = all.iter().filter_map(|s| self.at(&s.key).map(|t| (s.key.clone(), Some(sized(t, s))))).collect();
                self.change(new, app);
                self.read(app);
            }
            Event::Usual(keys) => self.usual(keys, app),
            Event::Drawn(line) => { self.change(vec![(String::new(), Some(Thing { is: Kind::Pen(line.to_vec()), ..Thing::default() }))], app); self.read(app) }
            Event::Joined { from, to } => { self.link.clear(); self.join(from, to, app) }
            Event::Pulled { from, x, y } => { self.wait = Some((from.into(), x, y - 32.0)); self.panel = Panel::None; self.show(Panel::Signs, app) }
            // A press on what is chosen begins to write there.
            Event::Again { key, x, y } => match self.at(key).map(|t| t.is.clone()) {
                Some(Kind::Shape(_)) => self.write(key, y > 36.0 && x > 50.0, app),
                Some(Kind::Card | Kind::Area) => self.write(key, false, app),
                _ => {}
            },
            // From the name of a shape to the line under it.
            Event::Next(key) => if let Some((_, id)) = key.split_once(' ') { self.write(id, true, app) },
            Event::Done("link") => self.link.clear(),
            Event::Done("name") => self.panel = Panel::None,
            Event::Done("" | "find" | "lines") => { self.panel = Panel::None; self.wait = None }
            Event::Done(_) => { self.settle(app); self.writes = None }
            Event::Remove(keys) => self.remove(keys, app),
            Event::Double(_) => { let of = self.picked(); self.again(&of, 30.0, app) }
            Event::Undo => self.step(true, app),
            Event::Redo => self.step(false, app),
            Event::Paste(words) => match &mut self.copied {
                // Each one lies beside the last.
                Some((w, of, n)) if w.trim() == words.trim() && !of.is_empty() => { *n += 30.0; let (of, n) = (of.clone(), *n); self.again(&of, n, app) }
                _ if words.trim().is_empty() => {}
                _ if words.lines().any(|l| l.contains("->")) => self.lines(words, app),
                _ => { let w: String = words.trim().chars().take(2000).collect(); self.add(Kind::Card, &w, None, app) }
            },
            Event::Pictures { all, x, y } => self.lay(all, (x, y), app),
            // Each field has the id of what it is on in its key.
            Event::Write(key) => {
                let said = app.field(key).to_owned();
                let Some((name, id)) = key.split_once(' ') else { return };
                let Some(i) = self.things.iter().position(|t| t.id == id) else { return };
                let was = self.things[i].clone();
                let t = &mut self.things[i];
                if name == "more" { t.more = said } else { t.words = said }
                if *t == was { return }
                if t.is == Kind::Card {
                    // As tall as it is when it was kept, so it doesn't jump when the last word is written.
                    t.h = words_tall(&t.words, t.w).max(t.own.map_or(84.0, |o| o.1));
                }
                self.unsaved.get_or_insert(was);
                app.again_in(0.2);
            }
            _ => {}
        }
    }
}

sandstone::plugin!(Page, "../plugin.json");

#[cfg(test)]
mod tests {
    use super::*;
    use sandstone::testing::Test;

    fn begin() -> Test<Page> {
        let mut t = Test::<Page>::new();
        t.canvas(Canvas { id: "c1".into(), name: "Plans".into(), ..Canvas::default() }, Vec::new());
        t
    }

    #[test]
    fn pictures_lie_beside_each_other_and_are_copied_and_undone() {
        let mut t = begin();
        let photo = |f: &str, w, h| Photo { file: f.into(), name: format!("{f}.jpg"), w, h };
        t.pictures(&[photo("a", 4000, 3000), photo("b", 100, 50)], 500.0, 400.0);
        let on = t.on_canvas("c1");
        let of = |t: &Thing| (t.is.clone(), t.x, t.y, t.w, t.h);
        // No larger than fits in sight, and a small one stays as small as it is.
        assert_eq!(on.iter().map(of).collect::<Vec<_>>(), [(Kind::Picture("a".into()), 200.0, 220.0, 480.0, 360.0), (Kind::Picture("b".into()), 700.0, 375.0, 100.0, 50.0)]);
        // The same one in the same place is beside the first.
        t.does("undo", &[]);
        assert!(t.on_canvas("c1").is_empty(), "both were one step");
        t.pictures(&[photo("a", 200, 200)], 0.0, 0.0);
        t.pictures(&[photo("a", 200, 200)], 0.0, 0.0);
        let on = t.on_canvas("c1");
        assert_eq!((on[0].x, on[0].y, on[1].x, on[1].y), (-100.0, -100.0, -76.0, -76.0));
        // Copied and pasted here it is a picture again, and not its name.
        t.chooses(&[&on[0].id]);
        t.does("copy", &[&on[0].id]);
        t.pastes("a.jpg");
        let on = t.on_canvas("c1");
        assert_eq!((on.len(), on[2].is.clone()), (3, Kind::Picture("a".into())));
        // An arrow leads from it.
        t.joins(&on[0].id, &on[1].id);
        assert_eq!(t.on_canvas("c1").len(), 4);
    }

    #[test]
    #[should_panic(expected = "no stage has .pictures()")]
    fn nothing_is_put_on_one_that_can_only_be_looked_at() {
        let mut t = Test::<Page>::new();
        t.canvas(Canvas { id: "c1".into(), name: "Theirs".into(), reads: true, ..Canvas::default() }, Vec::new());
        t.pictures(&[Photo { file: "a".into(), name: "a.jpg".into(), w: 10, h: 10 }], 0.0, 0.0);
    }

    #[test]
    fn cards_are_made_moved_joined_and_undone() {
        let mut t = begin();
        t.place(100.0, 50.0);
        t.press("shape");
        t.press("sign database");
        let on = t.on_canvas("c1");
        assert_eq!((on.len(), on[1].is.clone(), on[1].words.as_str()), (2, Kind::Shape("database".into()), "database"));
        let (a, b) = (on[0].id.clone(), on[1].id.clone());
        t.moves(&a, 300.0, 200.0);
        t.joins(&a, &b);
        // The same arrow twice is one.
        t.joins(&a, &b);
        assert_eq!(t.on_canvas("c1").len(), 3);
        assert_eq!((t.on_canvas("c1")[0].x, t.on_canvas("c1")[0].y), (300.0, 200.0));
        // What it joined goes too, and comes back.
        t.removes(&[&a]);
        assert_eq!(t.on_canvas("c1").len(), 1);
        t.press("undo");
        assert_eq!(t.on_canvas("c1").len(), 3);
        t.press("redo");
        assert_eq!(t.on_canvas("c1").len(), 1);
    }

    #[test]
    fn words_are_kept_after_a_moment_and_not_with_every_letter() {
        let mut t = begin();
        t.place(0.0, 0.0);
        let before = t.did("draw").len();
        let id = t.on_canvas("c1")[0].id.clone();
        let field = format!("words {id}");
        for w in ["H", "He", "Hello"] { t.write(&field, w); }
        assert_eq!(t.did("draw").len(), before);
        t.time();
        assert_eq!((t.did("draw").len(), t.on_canvas("c1")[0].words.as_str()), (before + 1, "Hello"));
        t.press("undo");
        assert_eq!(t.on_canvas("c1")[0].words, "");
        // Choosing something else keeps them too.
        t.press("redo");
        t.enters(&id);
        t.write(&field, "Bye");
        t.chooses(&[]);
        assert_eq!(t.on_canvas("c1")[0].words, "Bye");
        // And so does going somewhere else.
        t.enters(&id);
        t.write(&field, "Back");
        t.closes();
        assert_eq!(t.on_canvas("c1")[0].words, "Back");
    }

    #[test]
    fn what_somebody_else_took_off_stays_off() {
        let mut t = begin();
        t.place(0.0, 0.0);
        t.place(400.0, 0.0);
        t.place(800.0, 0.0);
        let ids: Vec<String> = t.on_canvas("c1").iter().map(|x| x.id.clone()).collect();
        t.joins(&ids[0], &ids[1]);
        t.moves(&ids[1], 400.0, 50.0);
        // It was being moved here at that moment.
        t.takes_off("c1", &ids[1]);
        t.moves(&ids[1], 400.0, 90.0);
        let left = |t: &Test<Page>| t.on_canvas("c1").iter().map(|x| x.id.clone()).collect::<Vec<_>>();
        assert_eq!(left(&t), [ids[0].clone(), ids[2].clone()]);
        // What is taken off here comes back whole, and a change of something that is gone doesn't bring it back.
        t.changed();
        t.does("undo", &[]);
        assert_eq!(left(&t), [ids[0].clone(), ids[2].clone()]);
        t.does("remove", &[&ids[2]]);
        assert_eq!(left(&t).len(), 1);
        t.does("undo", &[]);
        assert_eq!(left(&t).len(), 2);
    }

    #[test]
    fn drawn_sized_copied_and_doubled() {
        let mut t = begin();
        t.press("pen");
        t.draws(&[(10.0, 10.0), (40.0, 60.0), (90.0, 20.0)]);
        t.press("pen");
        t.place(0.0, 200.0);
        t.place(400.0, 200.0);
        let ids: Vec<String> = t.on_canvas("c1").iter().map(|x| x.id.clone()).collect();
        t.sizes(&ids[1], 300.0, 200.0);
        assert_eq!((t.on_canvas("c1")[1].w, t.on_canvas("c1")[1].own), (300.0, Some((300.0, 200.0))));
        t.usual(&[&ids[1]]);
        assert_eq!((t.on_canvas("c1")[1].w, t.on_canvas("c1")[1].own), (CARD[0], None));
        t.does("undo", &[]);
        assert_eq!(t.on_canvas("c1")[1].own, Some((300.0, 200.0)));
        // A line is drawn as much larger, from where it begins.
        t.sizes(&ids[0], 160.0, 100.0);
        assert!(matches!(&t.on_canvas("c1")[0].is, Kind::Pen(l) if l[..] == [(10.0, 10.0), (70.0, 110.0), (170.0, 30.0)]));
        t.does("undo", &[]);
        t.joins(&ids[1], &ids[2]);
        t.chooses(&[&ids[1], &ids[2]]);
        t.does("double", &[&ids[1], &ids[2]]);
        let on = t.on_canvas("c1");
        assert_eq!(on.len(), 7, "two cards and the arrow between them");
        assert!(matches!(&on[6].is, Kind::Arrow { from, to, .. } if *from == on[4].id && *to == on[5].id));
        t.does("undo", &[]);
        assert_eq!(t.on_canvas("c1").len(), 4);
        // A line moves with all of its points.
        t.moves(&ids[0], 110.0, 10.0);
        assert!(matches!(&t.on_canvas("c1")[0].is, Kind::Pen(l) if l.len() == 3));
        t.pastes("Just words");
        assert_eq!(t.on_canvas("c1")[4].words, "Just words");
    }

    #[test]
    fn canvases_are_renamed_removed_and_shown() {
        let mut t = begin();
        t.canvas(Canvas { id: "c2".into(), name: "Kitchen".into(), ..Canvas::default() }, vec![Thing { id: "a".into(), words: "Sink".into(), w: 220.0, h: 84.0, ..Thing::default() }]);
        t.changed();
        t.shows("c2");
        assert!(t.says("Sink"));
        t.press("rename");
        t.write("name", "New kitchen");
        t.press("named");
        assert!(t.says("New kitchen"));
        t.press("undo");
        assert!(!t.says("New kitchen") && t.says("Kitchen") && t.says("Sink"));
        t.press("redo");
        assert!(t.says("New kitchen"));
        // The same name again is no step.
        t.press("rename");
        t.press("named");
        t.press("undo");
        assert!(!t.says("New kitchen"));
        t.press("drop");
        assert!(!t.says("Sink") && t.says("Plans"));
        // One it doesn't know changes nothing.
        t.shows("zz");
        assert!(t.says("Plans"));
    }

    #[test]
    fn shapes_go_on_from_the_one_before_and_arrows_ask_what_goes_there() {
        let mut t = begin();
        t.command("shape");
        t.press("sign database");
        t.press("sign redis");
        let on = t.on_canvas("c1");
        assert!(matches!(&on[2].is, Kind::Arrow { from, to, .. } if *from == on[0].id && *to == on[1].id));
        // The arrow is a part of the same step.
        t.press("undo");
        assert_eq!(t.on_canvas("c1").len(), 1);
        t.press("close");
        t.pulls(&on[0].id, 500.0, 300.0);
        t.press("sign server");
        let on = t.on_canvas("c1");
        assert_eq!((on.len(), on[1].x, on[1].y), (3, 500.0, 268.0));
        // Connect waits for the next press.
        t.chooses(&[&on[1].id]);
        t.command("link");
        assert!(t.says("what to connect it to"));
        t.joins(&on[1].id, &on[0].id);
        assert!(!t.says("what to connect it to"));
        assert_eq!(t.on_canvas("c1").len(), 4);
        // Under all others, and over them.
        t.chooses(&[&on[1].id]);
        t.command("back");
        assert_eq!(t.on_canvas("c1")[0].id, on[1].id);
        t.command("front");
        assert_eq!(t.on_canvas("c1").last().unwrap().id, on[1].id);
    }

    #[test]
    fn it_says_when_it_may_not() {
        let mut t = begin();
        t.width(340.0);
        t.not_allowed("canvases");
        assert!(t.says("may not see your canvases"));
        let mut t = Test::<Page>::new();
        t.canvas(Canvas { id: "c1".into(), name: "Theirs".into(), reads: true, ..Canvas::default() }, vec![Thing { id: "a".into(), words: "Hi".into(), w: 220.0, h: 84.0, ..Thing::default() }]);
        assert!(t.says("only look at this one") && t.says("Hi"));
        t.place(0.0, 0.0);
        t.removes(&["a"]);
        assert_eq!(t.on_canvas("c1").len(), 1);
    }
}
