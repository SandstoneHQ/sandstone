//! What a plugin is drawn with. You say what a thing is and what it means, and Sandstone draws it, so that it looks
//! right in every theme, on a computer and on a phone.

use crate::day::Day;
use crate::json::Json;

/// One thing on the screen, and what is in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece(pub(crate) Json);

fn new(is: &str) -> Piece {
    Piece(Json::map().with("is", is))
}

fn holding(is: &str, kids: impl IntoIterator<Item = Piece>) -> Piece {
    new(is).set("in", Json::List(kids.into_iter().map(|k| k.0).collect()))
}

/// Things under each other.
pub fn column(kids: impl IntoIterator<Item = Piece>) -> Piece {
    holding("column", kids)
}

/// Things beside each other.
pub fn row(kids: impl IntoIterator<Item = Piece>) -> Piece {
    holding("row", kids)
}

/// A sheet of this size where each thing has a place of its own, see [`Piece::at`]. It grows and shrinks to the room there is.
pub fn layer(width: f32, height: f32, kids: impl IntoIterator<Item = Piece>) -> Piece {
    holding("layer", kids).set("size", vec![width, height])
}

/// A page without edges, for boards and drawings. Everything on it has a [`Piece::key`], a place with [`Piece::at`], a
/// [`Piece::width`] and a [`Piece::height`]. Sandstone does the moving, choosing, zooming and the arrows, so it is quick
/// with hundreds of things, and tells you afterwards: [`Event::Moved`](crate::Event::Moved) and those after it.
pub fn stage(key: &str, kids: impl IntoIterator<Item = Piece>) -> Piece {
    holding("stage", kids).set("key", key)
}

/// Columns with cards, from [`lane`]. Sandstone draws and moves them, with a mouse, a finger and the keys, so it is quick with
/// hundreds of cards, and tells you where one was dropped: [`Event::Drop`](crate::Event::Drop). A board that isn't in anything else
/// gets the whole page. What isn't a lane is in a line above them. There is one board in a page or a block.
pub fn board(lanes: impl IntoIterator<Item = Piece>) -> Piece {
    holding("board", lanes)
}

/// A column on a [`board`], with a name. Its cards are [`card`]s of notes, or things of your own: whatever is in a [`column`] with
/// [`Piece::drag`] is put on a card, and a press on it is that of the column. With [`Piece::on`] there is a New under the cards.
/// A [`menu`] in it opens at the top of the lane.
pub fn lane(id: &str, name: &str, cards: impl IntoIterator<Item = Piece>) -> Piece {
    // A note is only its id, so that a long board is short to say.
    let cards = cards.into_iter().map(|c| if let (Json::Str(k), Json::Str(n)) = (c.0.get("is"), c.0.get("note")) && k == "card" { Json::Str(n.clone()) } else { c.0 });
    new("lane").set("key", id).set("text", name).set("in", Json::List(cards.collect()))
}

/// A note as Kanban shows it: its title, how it begins, its day, its folder and who it is for. A press opens it, and it can be
/// dragged to a folder too.
pub fn card(note: &str) -> Piece {
    new("card").set("note", note)
}

/// A checkbox of a note, as Tasks shows it: its words, who it is for, when, and how it comes back. A press ticks it where it is, and
/// again takes that back. It can be dragged to a day. `level` is how many steps in it is.
pub fn task(id: &str, level: u8) -> Piece {
    // Not with format!, which is slow for thousands.
    let mut s = String::with_capacity(id.len() + 6);
    s.push_str(id);
    s.push(' ');
    if level > 9 { s.push(char::from(b'0' + level / 10 % 10)) }
    s.push(char::from(b'0' + level % 10));
    Piece(Json::Str(s))
}

/// The name of a note with its folder, for over its [`task`]s. A press opens it.
pub fn name(note: &str) -> Piece {
    Piece(Json::Str(format!("n {note}")))
}

/// A card of a board in a line, among [`task`]s: a box that puts it in the Done column, its title, its column, its day and its people. Take the
/// ids from [`App::work_in`](crate::App::work_in). With [`Piece::from`] it says which folder it is of. A press opens it.
pub fn todo(note: &str) -> Piece {
    Piece(Json::Str(format!("k {note}")))
}

/// The name of a folder or an Inbox with its colour, by the id of a [`Place`](crate::Place) or a [`Task::place`](crate::Task::place).
pub fn place(id: &str) -> Piece {
    new("place").set("place", id)
}

/// A task and the name of a note are only a few letters, because there can be thousands. This says the same in full, for whoever wants
/// to say more about one.
pub(crate) fn whole(j: Json) -> Json {
    let Json::Str(s) = &j else { return j };
    let w: Vec<&str> = s.split(' ').collect();
    match w[..] {
        ["n", note, ref above @ ..] => Json::map().with("is", "name").with("note", note).with("pad", vec![above.first().and_then(|a| a.parse().ok()).unwrap_or(0.0_f32), 0.0, 0.0, 0.0]),
        ["k", note, ref from @ ..] => Json::map().with("is", "todo").with("note", note).with("from", !from.is_empty()),
        [task, level, ref from @ ..] => Json::map().with("is", "task").with("task", task).with("level", level.parse().unwrap_or(0.0_f32)).with("from", !from.is_empty()),
        _ => Json::Null,
    }
}

/// Things under each other, as many as you like. Only those are made that can be seen, so thousands are as quick as ten. A
/// [`task`] or a [`name`] in it is only its id. Each is there once, and there are no fields in a list. In a note it has the first 200.
pub fn list(key: &str, kids: impl IntoIterator<Item = Piece>) -> Piece {
    new("list").set("key", key).set("in", Json::List(kids.into_iter().map(|k| k.0).collect()))
}

/// Notes as rows, with a column for the name, the status, the day, the folder and when it was edited, or fewer where there is no
/// room. A press on a name opens the note, and one on a status or a day changes it. All notes in a [`Piece::folder`] and in those below it,
/// or all that your plugin may read when that is `""`. Sandstone keeps them in the order you say with [`Piece::sorted`], also when one
/// changes, and only draws what can be seen, so thousands are as quick as ten.
///
/// With `.on("by")` the names of the columns can be pressed, and your plugin hears `by title`, `by status`, `by date` or `by edited`.
/// Rows that aren't in anything else get the whole page, and a [`bar`] in them is over it. There are such rows once in a page or a block,
/// and in a block the first 200 are there.
pub fn notes_in(folder: &str) -> Piece {
    new("notes").set("folder", folder)
}

/// The same with only these notes, by their ids, in the order you give them. With [`Piece::sorted`] you say which that is.
pub fn notes(ids: impl IntoIterator<Item = impl Into<String>>) -> Piece {
    new("notes").set("in", Json::List(ids.into_iter().map(|n| Json::Str(n.into())).collect()))
}

/// The people in a folder and those below it by their names, and all that you may see when it is empty: what they do, a press to call
/// or to write, and one on the name that opens their page. Over them is how many there are, and what is in it, with [`Piece::with`], stands
/// beside that. It needs `"people"` in `wants`, and nothing else from you. There are such rows once in a page or a block, and in a block
/// the first 200 are there.
///
/// With [`Piece::found_by`] each letter in a [`field`] finds some of them, a thousand as quickly as ten.
pub fn people_in(folder: &str) -> Piece {
    new("people").set("folder", folder)
}

/// The same with only these, by the ids of [`Contact`](crate::Contact).
pub fn people(ids: impl IntoIterator<Item = impl Into<String>>) -> Piece {
    let all = Json::List(ids.into_iter().map(|n| Json::Str(n.into())).collect());
    new("people").set("these", all)
}

/// The month that this day is in, with what is on each of its days. Sandstone draws it, with a small one on a phone where a press on a
/// day opens a list, and does the opening, ticking and dragging to another day, so it is quick with thousands of things. In it go
/// [`dates`]. There is one month in a page or a block.
///
/// A month that isn't in anything else gets the whole page, and the page is called like it. What else is in it stands beside it in
/// a column that is 196 points wide. In a narrow window that is in a menu, and on a phone only [`coming`] stands under the month. A
/// [`bar`] in it is for the ways to other months, and a [`float`] at the top stands over the days, for what has no room in the bar.
///
/// A press on a day begins a note with that date, in the [`Piece::folder`] of the month. With `.on("new")` your plugin hears
/// `new 2026-12-28` instead.
pub fn month(of: Day, kids: impl IntoIterator<Item = Piece>) -> Piece {
    holding("month", kids).set("month", of)
}

/// The week that this day is in, from Monday, with the hours under each other. What is in it is the same as in a [`month`], and Sandstone
/// does the same with it. What has an hour is as long as it goes on and can be dragged to another one, and what has none stands over the
/// hours. In a narrow window and on a phone the days are under each other, as a list.
///
/// With `.on("new")` a press on a day says `new 2026-12-28`, and one on an hour `new 2026-12-28 14:00`.
pub fn week(of: Day, kids: impl IntoIterator<Item = Piece>) -> Piece {
    month(of, kids).set("week", true)
}

/// Tasks without a date, which can be dragged to a day or an hour of the [`month`] or [`week`] they stand beside. Of its
/// [`Piece::folder`], or of all that your plugin may read.
pub fn undated() -> Piece {
    new("undated")
}

/// What is on which day, for a [`month`] or [`coming`]: the [`line`](crate::Dated::line)s of [`App::dated`](crate::App::dated) and
/// [`App::events_in`](crate::App::events_in), or lines you write yourself, such as `20450 n1f t3b`. That is the [number of the
/// day](Day), then a note with `n` before its id, and a task with `t`. There can be several of these, each with its own
/// [`keep`](crate::keep). Add something of your own with `.with(entry(…))`.
pub fn dates(lines: impl IntoIterator<Item = impl Into<String>>) -> Piece {
    new("dates").set("in", Json::List(lines.into_iter().map(|l| Json::Str(l.into())).collect()))
}

/// Something of your own on a day, in [`dates`]. Give it a [`Piece::color`], and [`Piece::on`] for a press. With [`Piece::drag`] it
/// can be dragged to another day, which is an [`Event::Drop`](crate::Event::Drop) with `2026-12-28` as `on`.
pub fn entry(day: Day, words: impl Into<String>) -> Piece {
    new("entry").set("day", day).set("text", words.into())
}

/// Coming up: the next things from today on, of the [`month`] it is in, or of the [`dates`] in it.
pub fn coming() -> Piece {
    new("coming")
}

/// The calendars that somebody connected, each with a box to hide it, and the way to add one. Only with `"calendars"` in `wants`.
/// Your plugin isn't told their links.
pub fn calendars() -> Piece {
    new("calendars")
}

/// Something to show or to hide: a box and what it is called. With [`Piece::place`] it has the name and the colour of a folder.
pub fn pick(words: impl Into<String>, on: bool) -> Piece {
    new("pick").set("text", words.into()).set("ticked", on)
}

/// The face of somebody, by the id that a [`Board`](crate::Board) has for them. In [`Piece::tip`] and [`Piece::label`], `{}` is their
/// name. Your plugin isn't told what they are called.
pub fn person(id: &str) -> Piece {
    new("person").set("who", id)
}

/// An arrow on a [`stage`], between two things by their keys. It finds its own way around the others.
pub fn wire(key: impl Into<String>, from: &str, to: &str) -> Piece {
    new("wire").set("key", key.into()).set("from", from).set("to", to)
}

pub fn text(s: impl Into<String>) -> Piece {
    new("text").set("text", s.into())
}

/// The name of a page or a part of it.
pub fn title(s: impl Into<String>) -> Piece {
    text(s).size(20.0).weight(650)
}

/// A quieter line.
pub fn small(s: impl Into<String>) -> Piece {
    text(s).size(13.0).color("soft")
}

/// One of Sandstone's icons, such as `check`, `plus`, `star` or `calendar`. The guide lists them.
pub fn icon(name: &str) -> Piece {
    new("icon").set("name", name)
}

/// The logo or the sign of something, as Canvas has them: `postgres`, `redis`, `stripe`, `github`, `database`, `user`…
/// It has its own colours. [`signs`](crate::signs) finds them by their names.
pub fn sign(name: &str) -> Piece {
    new("sign").set("name", name)
}

/// A line drawn by hand, for a [`stage`], as [`Event::Drawn`](crate::Event::Drawn) gives it. Give it a [`Piece::key`].
pub fn ink(points: &[(f32, f32)]) -> Piece {
    let least = |f: fn(&(f32, f32)) -> f32| points.iter().map(f).fold(f32::INFINITY, f32::min);
    let most = |f: fn(&(f32, f32)) -> f32| points.iter().map(f).fold(f32::NEG_INFINITY, f32::max);
    if points.is_empty() { return line([]) }
    let (x, y) = (least(|p| p.0), least(|p| p.1));
    line(points.iter().map(|p| (p.0 - x, p.1 - y))).color("ink").at(x, y).width((most(|p| p.0) - x).max(8.0)).height((most(|p| p.1) - y).max(8.0))
}

/// Something that lies over a [`stage`] and stays where it is while the page moves. `edge` is `bottom` for the tools, `top` for
/// a hint, `right` for a list to choose from (a sheet from below on a phone), `middle` for what an empty page says, and `chosen`
/// for what can be done with what is chosen: that one goes along with it, and is only there while something is.
pub fn float(edge: &str, kids: impl IntoIterator<Item = Piece>) -> Piece {
    holding("float", kids).set("edge", edge)
}

/// In a [`stage`], a [`board`], a [`month`] or [`notes_in`] that is the whole page: what stands in the bar over it, beside the name of your plugin, or with
/// `.align("end")` at the other end.
pub fn bar(kids: impl IntoIterator<Item = Piece>) -> Piece {
    holding("bar", kids)
}

/// A small button with an [`icon`] and a word, for a [`float`] or a [`menu`]. The word goes when there is no room. With no word
/// give it a [`Piece::label`]. `stage-ideas stage-doing stage-review stage-done` as the icon choose how far something is. `dot` as the icon is a colour to choose, with [`Piece::color`]. The key that a command in `plugin.json`
/// with the same name has is shown beside it.
pub fn tool(icon: &str, words: impl Into<String>) -> Piece {
    new("tool").set("icon", icon).set("text", words.into())
}

/// The menu for a [`bar`] to choose one tag with, as in Board and Table: All tags, and each of these with how many have it. `now` is the one that
/// was chosen, or `""`. Your plugin hears `tag` and the tag, or `tag` and nothing for all of them. `None` when there are no tags.
/// [`App::tags`](crate::App::tags) says which there are.
pub fn tag_menu(all: &[(String, usize)], now: &str) -> Option<Piece> {
    if all.is_empty() { return None }
    let line = |tag: &str, words: String, n: Option<usize>| {
        let on = tag == now;
        row([icon(if on { "check" } else { "tag" }).color("soft"), text(words).grow(1.0)].into_iter().chain(n.map(|n| small(n.to_string())))).gap(9.0).pads(6.0, 9.0).radius(7.0).least(32.0)
            .key(format!("tag {tag}")).on(format!("tag {tag}")).closes()
    };
    let lines = std::iter::once(line("", "All tags".into(), None)).chain(all.iter().take(40).map(|(t, n)| line(t, format!("#{t}"), Some(*n))));
    let (words, says) = if now.is_empty() { ("All tags".to_owned(), "Show only notes with a tag".to_owned()) } else { (format!("#{now}"), format!("Only notes with #{now}")) };
    Some(menu("tags", words, lines).label(says).width(240.0).picked(!now.is_empty()))
}

/// A name that opens a menu. In it go [`tool`]s, a [`rule`] between them, and [`text`] over a group.
pub fn menu(key: &str, words: impl Into<String>, kids: impl IntoIterator<Item = Piece>) -> Piece {
    holding("menu", kids).set("key", key).set("text", words.into())
}

/// A picture on a canvas, by the id of its file, see [`Kind::Picture`](crate::Kind::Picture).
pub fn picture(file: &str) -> Piece {
    new("picture").set("file", file)
}

/// The first picture of a note that your plugin may read.
pub fn cover(note: &str) -> Piece {
    new("cover").set("note", note)
}

/// A line across.
pub fn rule() -> Piece {
    new("rule")
}

/// Takes the room that is left, so that what comes after it stands at the end.
pub fn space() -> Piece {
    new("row").grow(1.0)
}

/// Needs [`Piece::on`] to do something.
pub fn button(words: impl Into<String>) -> Piece {
    new("button").set("text", words.into())
}

/// A box to tick. Needs [`Piece::on`] to do something.
pub fn check(on: bool) -> Piece {
    new("check").set("ticked", on)
}

/// Where somebody writes. Read what is in it with [`App::field`](crate::App::field). With [`Piece::on`], Return does that.
pub fn field(key: &str, hint: &str) -> Piece {
    new("field").set("key", key).set("hint", hint)
}

pub fn dot(radius: f32) -> Piece {
    new("dot").set("r", radius)
}

/// Lines from point to point, on a [`layer`].
pub fn line(points: impl IntoIterator<Item = (f32, f32)>) -> Piece {
    new("line").set("points", spots(points))
}

/// A filled shape, on a [`layer`].
pub fn shape(points: impl IntoIterator<Item = (f32, f32)>) -> Piece {
    new("shape").set("points", spots(points))
}

/// A part of a ring: from 0 to 1 is all the way around, beginning at the top.
pub fn ring(from: f32, to: f32, radius: f32, thick: f32) -> Piece {
    new("ring").set("from", from).set("to", to).set("r", radius).set("thick", thick)
}

fn spots(points: impl IntoIterator<Item = (f32, f32)>) -> Json {
    Json::List(points.into_iter().map(|(x, y)| Json::from(vec![x, y])).collect())
}

/// Kinds are `bars stack line area pie rank funnel heat spark meter`. `labels` stand along the bottom. Add what is drawn with [`Piece::series`].
pub fn chart(kind: &str, labels: impl IntoIterator<Item = impl Into<String>>) -> Piece {
    new("chart").set("kind", kind).set("labels", Json::List(labels.into_iter().map(|l| Json::Str(l.into())).collect())).set("series", Json::List(Vec::new()))
}

/// Rows of words. A column whose name begins with `#` holds numbers, which stand on the right.
pub fn table(heads: impl IntoIterator<Item = impl Into<String>>, rows: impl IntoIterator<Item = Vec<String>>) -> Piece {
    new("table").set("heads", Json::List(heads.into_iter().map(|l| Json::Str(l.into())).collect())).set("rows", Json::List(rows.into_iter().map(Json::from).collect()))
}

impl Piece {
    /// Any field by its name, for one that has no method here.
    pub fn set(mut self, key: &str, v: impl Into<Json>) -> Piece {
        self.0 = whole(self.0);
        self.0.set(key, v);
        self
    }

    /// One more thing in it.
    pub fn with(mut self, kid: Piece) -> Piece {
        let mut all = self.0.get("in").list().to_vec();
        all.push(kid.0);
        self.0.set("in", Json::List(all));
        self
    }

    /// Changes it only when that is so: `.when(done, |p| p.color("soft"))`.
    pub fn when(self, so: bool, f: impl FnOnce(Piece) -> Piece) -> Piece {
        if so { f(self) } else { self }
    }

    /// What a press on it is called. Your plugin hears [`Event::Press`](crate::Event::Press) with these words.
    /// An address that begins with `https://` is opened in the browser instead.
    pub fn on(self, what: impl Into<String>) -> Piece {
        self.set("on", what.into())
    }

    /// Colours have names, so that they fit every theme: `ink soft line wash paper accent good bad warn`, then
    /// `blue orange aqua yellow pink green violet red`, `ramp 0.4` for little to much, and `#1b7f5a` for one of your own. `yellow 20%`
    /// is a pale one, for what lies behind words.
    pub fn color(self, name: &str) -> Piece {
        self.set("color", name)
    }

    /// The colour behind it.
    pub fn fill(self, name: &str) -> Piece {
        self.set("fill", name)
    }

    pub fn border(self, name: &str) -> Piece {
        self.set("border", name)
    }

    pub fn radius(self, n: f32) -> Piece {
        self.set("radius", n)
    }

    /// Between the things in it.
    pub fn gap(self, n: f32) -> Piece {
        self.set("gap", n)
    }

    /// Around what is in it, on every side.
    pub fn pad(self, n: f32) -> Piece {
        self.set("pad", n)
    }

    /// Above and below, then left and right.
    pub fn pads(self, tall: f32, wide: f32) -> Piece {
        self.set("pad", vec![tall, wide, tall, wide])
    }

    pub fn width(self, n: f32) -> Piece {
        self.set("w", n)
    }

    /// Of the room there is, from 0 to 1.
    pub fn part(self, n: f32) -> Piece {
        self.set("w", format!("{}%", n * 100.0))
    }

    pub fn height(self, n: f32) -> Piece {
        self.set("h", n)
    }

    /// At least this high.
    pub fn least(self, n: f32) -> Piece {
        self.set("least", n)
    }

    /// Takes a share of the room that is left.
    pub fn grow(self, n: f32) -> Piece {
        self.set("grow", n)
    }

    /// Where the things in it stand along it: `start center end between`.
    pub fn align(self, how: &str) -> Piece {
        self.set("align", how)
    }

    /// Where they stand across it: `start center end stretch`.
    pub fn across(self, how: &str) -> Piece {
        self.set("across", how)
    }

    /// Words, or the things in a row, go on in the next line.
    pub fn wrap(self) -> Piece {
        self.set("wrap", true)
    }

    /// Words end after so many lines. A [`field`] with more than one takes several lines.
    pub fn lines(self, n: u32) -> Piece {
        self.set("lines", n)
    }

    pub fn size(self, n: f32) -> Piece {
        self.set("size", n)
    }

    /// From 300 to 800. Words are 450 by themselves.
    pub fn weight(self, n: u32) -> Piece {
        self.set("weight", n)
    }

    pub fn bold(self) -> Piece {
        self.weight(650)
    }

    pub fn mono(self) -> Piece {
        self.set("mono", true)
    }

    /// The one button that matters most.
    pub fn strong(self) -> Piece {
        self.set("strong", true)
    }

    /// From 0, which can't be seen, to 1.
    pub fn faint(self, n: f32) -> Piece {
        self.set("faint", n)
    }

    /// What a [`field`] says when it is drawn for the first time.
    pub fn value(self, words: impl Into<String>) -> Piece {
        self.set("value", words.into())
    }

    /// Your plugin hears [`Event::Write`](crate::Event::Write) after every letter in this [`field`]. Without it, read the
    /// field when something is pressed.
    pub fn live(self) -> Piece {
        self.set("live", true)
    }

    /// Somebody can write in this [`field`] as soon as it is there.
    pub fn focus(self) -> Piece {
        self.set("focus", true)
    }

    /// Shown when somebody points at it.
    pub fn tip(self, words: impl Into<String>) -> Piece {
        self.set("tip", words.into())
    }

    /// Read aloud to somebody who can't see it. Give one to everything that can be pressed and has no words.
    pub fn label(self, words: impl Into<String>) -> Piece {
        self.set("label", words.into())
    }

    /// A name of its own, for things that come, go and move.
    pub fn key(self, k: impl Into<String>) -> Piece {
        self.set("key", k.into())
    }

    /// Its place on a [`layer`].
    pub fn at(self, x: f32, y: f32) -> Piece {
        self.set("at", vec![x, y])
    }

    /// It can be dragged, and is called this.
    pub fn drag(self, what: impl Into<String>) -> Piece {
        self.set("drag", what.into())
    }

    /// Things can be dropped on it, and it is called this.
    pub fn drop(self, what: impl Into<String>) -> Piece {
        self.set("drop", what.into())
    }

    /// What doesn't fit can be scrolled to.
    pub fn scroll(self) -> Piece {
        self.set("scroll", true)
    }

    /// Of a [`tool`]: it is on. Of a [`menu`]: something other than the usual was chosen in it.
    pub fn picked(self, on: bool) -> Piece {
        self.set("picked", on)
    }

    /// In a [`menu`]: a press on it was the choice, so the menu closes, as with a [`button`].
    pub fn closes(self) -> Piece {
        self.set("closes", true)
    }

    /// Room above it.
    pub fn above(mut self, n: f32) -> Piece {
        if let Json::Str(s) = &mut self.0 && s.starts_with("n ") && s.matches(' ').count() == 1 {
            s.push_str(&format!(" {n}"));
            return self;
        }
        self.set("pad", vec![n, 0.0, 0.0, 0.0])
    }

    /// It is the name of a part of the page, for somebody who listens to it.
    pub fn heading(self) -> Piece {
        self.set("head", true)
    }

    /// Of a [`task`]: it says which note it is from. Of a [`todo`]: it says which folder.
    pub fn from(mut self) -> Piece {
        if let Json::Str(s) = &mut self.0 {
            if !s.ends_with(" f") { s.push_str(" f") }
            return self;
        }
        self.set("from", true)
    }

    /// Of a [`field`]: Return sends what is in it and empties it at once, for the next.
    pub fn clears(self) -> Piece {
        self.set("clears", true)
    }

    /// A [`field`] that looks like the words it is in the place of, or a [`button`] without a line around it.
    pub fn plain(self) -> Piece {
        self.set("plain", true)
    }

    /// Tab in this [`field`] is [`Event::Next`](crate::Event::Next).
    pub fn tabs(self) -> Piece {
        self.set("tabs", true)
    }

    /// With a soft shadow, as something that lies on a page.
    pub fn lifted(self) -> Piece {
        self.set("lifted", true)
    }

    /// Of a [`lane`]: how far things in it are, `ideas doing review done`. It has the sign for that before its name. The signs are icons
    /// too, such as `stage-doing`.
    pub fn stage(self, name: &str) -> Piece {
        self.set("stage", name)
    }

    /// Of [`notes_in`] and [`notes`]: they are in the order of `title`, `status`, `date` or `edited`, or the other way round when it is
    /// `down`. For `edited` the newest is first, and last when it is `down`. What has nothing there is last both ways.
    pub fn sorted(self, by: &str, down: bool) -> Piece {
        self.set("by", by).set("down", down)
    }

    /// Of [`notes_in`] and [`notes`]: only those with this tag, or all when it is `""`. [`App::tags`](crate::App::tags) says which there are.
    pub fn tagged(self, tag: &str) -> Piece {
        self.set("tag", tag)
    }

    /// Of [`people_in`] and [`people`]: only those that the words in the field with this key find, by name, work, phone or email.
    pub fn found_by(self, field: &str) -> Piece {
        self.set("find", field)
    }

    /// Of a [`field`]: the sign at its beginning, by the name of an [`icon`], such as `search`.
    pub fn icon(self, name: &str) -> Piece {
        self.set("icon", name)
    }

    /// Of a [`pick`]: the folder or Inbox it stands for, by the id of a [`Place`](crate::Place).
    pub fn place(self, id: &str) -> Piece {
        self.set("place", id)
    }

    /// Of a [`board`] or a [`month`]: the folder it is of. Cards of notes from another one say where they are, and a new note on a day
    /// goes in there.
    pub fn folder(self, id: &str) -> Piece {
        self.set("folder", id)
    }

    /// On a stage: the next press on a thing joins this one to it. You hear [`Event::Joined`](crate::Event::Joined), or
    /// [`Event::Chosen`](crate::Event::Chosen) when somebody thought better of it.
    pub fn linking(self, key: &str) -> Piece {
        self.set("link", key)
    }

    /// On a stage: people can move it.
    pub fn moves(self) -> Piece {
        self.set("moves", true)
    }

    /// On a stage: it lies under the others, arrows go through it, and what is in it moves with it.
    pub fn behind(self) -> Piece {
        self.set("behind", true)
    }

    /// On a stage: people can make it larger and smaller at any side or corner, see [`Event::Sized`](crate::Event::Sized).
    pub fn sizes(self) -> Piece {
        self.set("sizes", true)
    }

    /// The same, but never smaller than this.
    pub fn sizes_from(self, w: f32, h: f32) -> Piece {
        self.set("sizes", vec![w, h])
    }

    /// With [`Piece::sizes_from`]: it is always as wide for its height as it was.
    pub fn keeps(self) -> Piece {
        self.set("keeps", true)
    }

    /// For a stage: people can paste pictures and drop them on it, see [`Event::Pictures`](crate::Event::Pictures).
    pub fn pictures(self) -> Piece {
        self.set("pictures", true)
    }

    /// For a stage: a drag on an empty place draws a line, see [`Event::Drawn`](crate::Event::Drawn).
    pub fn pen(self) -> Piece {
        self.set("pen", true)
    }

    /// For a stage: these are chosen, by their keys, for example what was just made. Say what
    /// [`Event::Chosen`](crate::Event::Chosen) told you otherwise.
    pub fn chosen(self, keys: &[String]) -> Piece {
        self.set("chosen", keys.to_vec())
    }

    /// For a stage: it shows this canvas, and the key of each thing on it is its id. Then people see each other on it:
    /// their pointers, what they move while they move it, and their comments. Sandstone does all of that, and the plugin
    /// isn't told who is there.
    pub fn canvas(self, id: &str) -> Piece {
        self.set("canvas", id)
    }

    /// For a stage: people can pull arrows from one thing to another.
    pub fn joins(self) -> Piece {
        self.set("joins", true)
    }

    /// Words on a [`wire`].
    pub fn says(self, words: &str) -> Piece {
        self.set("text", words)
    }

    /// A wire with a point at both ends.
    pub fn both(self) -> Piece {
        self.set("both", true)
    }

    /// How thick a [`line`] is.
    pub fn thick(self, n: f32) -> Piece {
        self.set("thick", n)
    }

    pub fn dash(self) -> Piece {
        self.set("dash", true)
    }

    /// One more set of numbers in a [`chart`].
    pub fn series(mut self, name: &str, values: impl IntoIterator<Item = f64>) -> Piece {
        let mut all = self.0.get("series").list().to_vec();
        all.push(Json::map().with("name", name).with("values", Json::List(values.into_iter().map(Json::Num).collect())));
        self.0.set("series", Json::List(all));
        self
    }

    /// How numbers are written in a [`chart`]: `plain compact percent usd eur gbp bytes ms`, or `2` for two digits after the point.
    pub fn format(self, f: &str) -> Piece {
        self.set("format", f)
    }
}
