//! The page about agents: which are connected and what each may do where, the list of actions, and what they did. Also
//! the window that connects one, and the card in the corner when one asks.

use rune::{Align, Color, Cursor, El, Side, Tx, col, el, hex, icon, row, text};

use super::acts::{self, Tool};
use super::ops::Line;
use super::{Agent, KNOWN, LEVELS, Level, Spot, Tab, far, key, setup};
use crate::app::App;
use crate::apps::{self, canvas};
use crate::library::Undo;
use crate::list::{lit, tool};
use crate::menu::{item, line};
use crate::over::{self, Over};
use crate::popup::{self, At, Menu};
use crate::spaces::{self, Within};
use crate::store::{Back, Did};
use crate::theme::{self, Theme};
use crate::{icons, logos, stage, ui, when};
use crate::ui::SoftEdge;

const WIDE: f32 = 820.0;

/// The mark of an agent. One we don't know has that of the protocol.
pub fn glyph(id: &str, size: f32, t: Theme) -> El {
    let id = if KNOWN.iter().any(|k| k.0 == id) { id } else { "mcp" };
    canvas::view::glyph(canvas::shape(id), size, t)
}

/// The same on white, whatever the theme.
pub fn plain_glyph(id: &str, size: f32) -> El {
    let s = canvas::shape(if KNOWN.iter().any(|k| k.0 == id) { id } else { "mcp" });
    icon(&s.icon, size).color(s.color.map_or(Color::srgb_u8(0x11, 0x11, 0x11), |[r, g, b]| Color::srgb_u8(r, g, b)))
}

pub fn badge(id: &str, big: bool, t: Theme) -> El {
    let (size, round, inside) = if big { (44.0, 12.0, 24.0) } else { (32.0, 8.0, 18.0) };
    el().size(size, size).min_w(size).radius(round).center().fill(t.lift).border(1.0, t.line).child(glyph(id, inside, t))
}

/// Where this program is, as other programs start it.
fn program(s: &App) -> String {
    let here = s.installed.then(|| std::env::current_exe().ok()).flatten();
    here.map_or_else(|| "sandstone".into(), |p| p.display().to_string())
}

fn about(t: Theme, words: &str) -> El {
    text(words.to_owned()).font(theme::UI_LINE).color(t.soft).w_full().max_w(640.0).wrap()
}

pub fn view(s: &App, t: Theme, room: (f32, f32)) -> El {
    let w = (room.0 - if t.phone { 40.0 } else { 48.0 }).min(WIDE);
    let a = &s.agents;
    let tabs = [("ag-who", "Agents", Tab::Who), ("ag-acts", "Actions", Tab::Acts), ("ag-log", if t.phone { "History" } else { "What they did" }, Tab::Log)];
    let [who, acts, log] = tabs.map(|(key, name, to)| (key, name, a.tab == to));
    let seg = ui::seg(t, "About agents", [
        (who.0, who.1, who.2, |s: &mut App, _: &mut Tx| s.agents.tab = Tab::Who),
        (acts.0, acts.1, acts.2, |s: &mut App, _: &mut Tx| s.agents.tab = Tab::Acts),
        (log.0, log.1, log.2, |s: &mut App, _: &mut Tx| s.agents.tab = Tab::Log),
    ]);
    let any = a.on().next().is_some();
    let head = row().w_full().flex_wrap().gap(if t.phone { 8.0 } else { 16.0 }).items_center().pt(if t.phone { 12.0 } else { 20.0 }).pb(if t.phone { 12.0 } else { 20.0 })
        .child(el().w(if t.phone { w } else { 340.0_f32.min(w) }).child(seg))
        .children((!t.phone).then(|| el().grow(1.0)))
        .children(any.then(|| ui::switch(t, "ag-on", "Agents may use Sandstone", !a.paused, |s, _| { let on = !s.agents.paused; s.pause_agents(on) })));
    let body = match a.tab {
        Tab::Who if any => connected(s, t, w),
        Tab::Who => none(s, t, w),
        Tab::Acts => actions(s, t, w),
        Tab::Log => list(s, t, w),
    };
    apps::scroll(row().w_full().justify_center().child(col().w(w).pb(if t.phone { crate::phone::end(s) } else { 48.0 }).child(head).child(body)))
}

// Who is connected.

fn trouble(s: &App, t: Theme) -> Option<El> {
    let words = s.agents.trouble.clone()?;
    Some(notice(t, "Agents can\u{2019}t reach Sandstone", words))
}

fn notice(t: Theme, name: &str, words: impl Into<String>) -> El {
    row().w_full().px(16.0).py(14.0).mb(14.0).gap(12.0).items_center().radius(12.0).fill(t.red.alpha(0.09)).role("status").label(name.to_owned())
        .child(icon(&icons::STOP, 18.0).color(t.red))
        .child(col().grow(1.0).min_w(0.0).child(text(name.to_owned()).font(theme::UI_STRONG).color(t.ink)).child(text(words.into()).font(theme::UI).color(t.ink).w_full().wrap()))
}

fn none(s: &App, t: Theme, w: f32) -> El {
    col().w_full().children(trouble(s, t))
        .child(col().w_full().items_center().pt(34.0).pb(30.0)
            .child(icon(&logos::AGENTS, 64.0))
            .child(text("Let an agent use your notes").font(theme::UI_PAGE).color(t.ink).pt(18.0))
            .child(text("Claude, Codex, Cursor and others can find, write and organise notes, and use your apps. They see nothing until you choose a space.")
                .font(theme::UI_LEAD).color(t.soft).w(500.0_f32.min(w)).wrap().align(Align::Center).pt(8.0)))
        .children((!key::POCKET).then(|| tiles(s, t, w))).children(key::tiles(s, t, w))
}

/// Those that can still be connected.
fn tiles(s: &App, t: Theme, w: f32) -> El {
    let n = ((w + 10.0) / 246.0).floor().max(1.0);
    let wide = ((w - (n - 1.0) * 10.0) / n).floor();
    let on = |id: &str| s.agents.get(id).is_some_and(|a| a.on);
    let ours = KNOWN.iter().filter(|k| k.0 == "mcp" || !on(k.0)).map(|k| (k.0.to_owned(), k.2.to_owned()));
    // One that isn't on our list and was disconnected.
    let others = s.agents.all.iter().filter(|a| !a.on && KNOWN.iter().all(|k| k.0 != a.id)).map(|a| (a.id.clone(), a.name.clone()));
    row().w_full().flex_wrap().gap(10.0).children(others.chain(ours).map(|(id, name)| {
        let to = id.clone();
        row().key(format!("connect-{id}")).w(wide).h(56.0).px(14.0).gap(13.0).items_center().radius(10.0).border(1.0, t.line).hover_fill(t.wash)
            .role("button").label(format!("Connect {name}")).focusable(true).focus_ring(2.0, 1.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| connect(s, &to, tx))
            .child(glyph(&id, 24.0, t)).child(text(name).font(theme::UI_ON).color(t.ink).grow(1.0).min_w(0.0).truncate())
            .child(icon(&icons::CHEV, 16.0).color(t.soft))
    }).collect::<Vec<_>>())
}

fn connected(s: &App, t: Theme, w: f32) -> El {
    let paused = s.agents.paused.then(|| notice(t, "All agents are paused", "They can\u{2019}t read or change anything until you turn this back on."));
    let all = col().w_full().gap(14.0).opacity(if s.agents.paused { 0.5 } else { 1.0 }).children(s.agents.on().map(|a| agent(s, t, a, w)));
    col().w_full().children(trouble(s, t)).children(paused).child(all)
        .children((!key::POCKET).then(|| col().w_full().child(text("Connect another").font(theme::UI_PART).color(t.ink).pt(32.0).pb(12.0)).child(tiles(s, t, w)))).children(key::tiles(s, t, w))
}

/// "Last used today at 14:05"
fn last(s: &App, a: &Agent) -> String {
    let from = a.there.as_ref().map_or(String::new(), |t| match (t.web, t.place.as_str()) { (true, _) => ", on the web".into(), (_, "") => String::new(), (_, p) => format!(", from {p}") });
    let Some(at) = a.seen else { return if a.there.is_some() { "Its key wasn\u{2019}t used yet" } else { "Not used yet" }.into() };
    let (day, today) = ((at + s.offset).div_euclid(86_400), when::today(s.offset));
    match today - day {
        0 => format!("Last used today at {}{from}", time(s, at)),
        1 => format!("Last used yesterday at {}{from}", time(s, at)),
        _ => format!("Last used {}{from}", when::day_words(day, today)),
    }
}

fn time(s: &App, at: i64) -> String {
    when::clock(((at + s.offset).rem_euclid(86_400) / 60) as u16)
}

fn agent(s: &App, t: Theme, a: &Agent, w: f32) -> El {
    let key = format!("agent-{}", a.id);
    let (who, at) = (a.id.clone(), key.clone());
    let more = lit(tool("more", &icons::MORE, "Options", t).key(key).label(format!("Options for {}", a.name)), matches!(&s.menu, Some(Menu::Agent { who, .. }) if *who == a.id), t)
        .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Agent { who: who.clone(), at: At::Key(at.clone()) }, tx));
    let mut c = col().key(format!("card-{}", a.id)).w_full().radius(12.0).fill(t.lift).border(1.0, t.hair).shadow(1.0, 3.0, Color::BLACK.alpha(if t.dark { 0.0 } else { 0.04 }))
        .child(row().w_full().px(16.0).py(16.0).gap(14.0).items_center().child(badge(s.agents.kind(&a.id), true, t))
            .child(col().grow(1.0).min_w(0.0).child(text(a.name.clone()).font(theme::UI_HEAD).color(t.ink).w_full().truncate()).child(ui::small(t, last(s, a)).w_full().wrap())).child(more));
    for space in s.all_spaces() {
        c = c.child(place(s, t, a, space, None, w));
        for (f, _) in s.tree_in(space, true) {
            if a.levels.iter().any(|l| l.0 == Spot::Folder(f)) {
                c = c.child(place(s, t, a, s.kept_in(Some(f), space), Some(f), w));
            }
        }
    }
    let free: Vec<El> = a.free.iter().filter_map(|(act, at)| {
        let tool = acts::get(act)?;
        let name = match at { Spot::Space(x) => s.space_name(*x).to_owned(), Spot::Folder(f) => s.folder(*f)?.name.clone() };
        let (who, act, at) = (a.id.clone(), act.clone(), *at);
        Some(row().w_full().h(40.0).pl(16.0).pr(10.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.hair)
            .child(el().w(20.0).center().child(icon(&icons::CHECK, 14.0).color(t.soft)))
            .child(text(format!("Doesn\u{2019}t ask for \u{201c}{}\u{201d} in {name}", tool.name)).font(theme::UI).color(t.soft).grow(1.0).min_w(0.0).truncate())
            .child(tool_x(format!("again-{}-{act}-{}", a.id, at.write()), "Ask again", t).on_press(move |s: &mut App| super::ask_again(s, &who, &act, at))))
    }).collect();
    c.children(free)
}

fn tool_x(key: String, name: &'static str, t: Theme) -> El {
    tool("x", &icons::X, name, t).key(key)
}

/// A space, or a folder with a level of its own.
fn place(s: &App, t: Theme, a: &Agent, space: spaces::Id, folder: Option<u64>, w: f32) -> El {
    let at = folder.map_or(Spot::Space(space), Spot::Folder);
    let now = s.chosen_level(a, space, folder);
    let who = a.id.clone();
    let (mark, name, end) = match folder {
        None => {
            let key = format!("apart-{}-{}", a.id, at.write());
            let (k, w2) = (key.clone(), who.clone());
            let b = tool("apart", &icons::NEWF, "Choose for one folder", t).key(key)
                .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::AgentFolder { who: w2.clone(), space, at: At::Key(k.clone()) }, tx));
            let open = matches!(&s.menu, Some(Menu::AgentFolder { who, space: x, .. }) if *who == a.id && *x == space);
            let has = s.folders.iter().any(|f| s.around(f.space) == space);
            let mark = if s.spaces.is_empty() { icon(&icons::NOTES, 18.0).color(t.soft) } else { spaces::mark(s, t, Within::Only(space)) };
            let name = if s.spaces.is_empty() { "Your notes".to_owned() } else { s.space_name(space).to_owned() };
            (el().w(20.0).center().child(mark), name, if has { lit(b, open, t) } else { el().w(28.0) })
        }
        Some(f) => {
            let w2 = who.clone();
            let tint = s.folder(f).and_then(|f| f.color.as_deref()).and_then(hex).unwrap_or(t.soft);
            let path = s.path(f).iter().map(|f| s.folder_name(Some(*f)).to_owned()).collect::<Vec<_>>().join(" / ");
            let b = tool_x(format!("same-{}-{f:x}", a.id), "Same as the space", t).on_press(move |s: &mut App, tx: &mut Tx| same(s, &w2, space, f, tx));
            (el().w(20.0).center().child(icon(s.folder_icon(f), 16.0).color(tint)), path, b)
        }
    };
    let small = w < 620.0;
    // The key of what is around a folder opens the folder too, so this one is only kept from an agent elsewhere by not being sent to it.
    let inside = folder.is_some_and(|f| s.chosen_level(a, space, s.folder(f).and_then(|f| f.parent)) > Level::Off);
    let does = if now == Level::Off && inside && a.there.is_some() { "Never sent to it. To lock it as well, move it to a space that is off" } else { now.about() };
    let about = row().grow(1.0).min_w(0.0).gap(12.0).items_center().child(mark)
        .child(col().grow(1.0).min_w(0.0).child(text(name.clone()).font(theme::UI_ON).color(t.ink).w_full().truncate()).child(text(does).font(theme::UI_SMALL).color(t.soft).w_full().wrap())).child(end);
    let pick = levels(t, a, at, now, &name).w(if small { w - 34.0 } else { 312.0 }).min_w(if small { 0.0 } else { 312.0 });
    let r = if small { col().gap(10.0).child(about.w_full()) } else { row().gap(12.0).items_center().child(about) };
    r.key(format!("may-{}-{}", a.id, at.write())).w_full().pl(if folder.is_some() && !small { 48.0 } else { 16.0 }).pr(16.0).py(12.0).border_sides([1.0, 0.0, 0.0, 0.0], t.hair).child(pick)
}

fn levels(t: Theme, a: &Agent, at: Spot, now: Level, place: &str) -> El {
    let mut r = row().h(if t.phone { 42.0 } else { 32.0 }).px(2.0).py(2.0).radius(8.0).fill(t.chosen).role("radiogroup").label(format!("What {} may do in {place}", a.name));
    for l in LEVELS {
        let (on, who) = (l == now, a.id.clone());
        let b = el().key(format!("lv-{}-{}-{}", a.id, at.write(), l.id())).grow(1.0).flex_basis(0.0).min_w(0.0).h_full().radius(6.0).center()
            .role("radio").label(l.name()).checked(on).focusable(true).focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true)
            .on_press(move |s: &mut App, tx: &mut Tx| choose(s, &who, at, l, tx))
            .child(text(l.name()).font(if on { theme::UI_ON } else { theme::UI }).color(if on { t.ink } else { t.soft }));
        r = r.child(if on { b.fill(t.seg).border(1.0, t.hair).shadow(1.0, 2.0, Color::BLACK.alpha(0.08)) } else { b.hover_fill(t.wash) });
    }
    r
}

fn spot_name(s: &App, at: Spot) -> String {
    match at {
        Spot::Space(_) if s.spaces.is_empty() => "your notes".into(),
        Spot::Space(x) => s.space_name(x).into(),
        Spot::Folder(f) => s.folder_name(Some(f)).into(),
    }
}

pub fn choose(s: &mut App, who: &str, at: Spot, l: Level, tx: &mut Tx) {
    let was = s.set_level(who, at, Some(l));
    if l == Level::Change && was != Some(l) {
        let words = format!("{} can change {} without asking", s.agents.name(who), spot_name(s, at));
        s.say(words, Some(Undo::Level { who: who.into(), at, was }), tx);
    }
}

/// The folder has the level of what is around it again.
fn same(s: &mut App, who: &str, space: spaces::Id, f: u64, tx: &mut Tx) {
    let was = s.set_level(who, Spot::Folder(f), None);
    let Some(l) = s.agents.get(who).map(|a| s.chosen_level(a, space, Some(f))) else { return };
    let words = format!("{} is on \u{201c}{}\u{201d} again, the same as its space", s.folder_name(Some(f)), l.name());
    s.say(words, Some(Undo::Level { who: who.into(), at: Spot::Folder(f), was }), tx);
}

pub fn menu(s: &App, t: Theme, who: &str) -> El {
    let (a, b) = (who.to_owned(), who.to_owned());
    let there = s.agents.get(who).and_then(|a| a.there.as_ref());
    let how = match there {
        None => Some(popup::act("ag-how", &icons::PLUG, "How it is connected", t, move |s, tx| show(s, &a, tx))),
        Some(x) if x.web => None,
        Some(_) => Some(popup::act("ag-key", &icons::KEY, "Make a new key", t, move |s, tx| key::renew(s, &a, tx))),
    };
    popup::list(t, "Agent")
        .child(popup::act("ag-did", &icons::CLOCK, "What it did", t, |s, _| s.agents.tab = Tab::Log))
        .children(how)
        .child(line(t))
        .child(popup::act("ag-off", &icons::TRASH, "Disconnect", t, move |s, tx| disconnect(s, &b, tx)))
}

/// Which folder gets a level of its own.
pub fn folder_menu(s: &App, t: Theme, who: &str, space: spaces::Id) -> El {
    let rows: Vec<El> = s.tree_in(space, true).into_iter().filter_map(|(id, depth)| {
        let (f, a) = (s.folder(id)?, s.agents.get(who)?);
        let own = a.levels.iter().any(|l| l.0 == Spot::Folder(id));
        let (now, who) = (s.chosen_level(a, f.space, Some(id)), who.to_owned());
        Some(item(format!("af{id:x}"), s.folder_icon(id), f.name.clone(), t).tint(f.color.as_deref().and_then(hex)).end(if own { now.name() } else { "" }).el()
            .pl(9.0 + depth as f32 * 16.0).focusable(true).on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                s.set_level(&who, Spot::Folder(id), Some(now));
                tx.focus(format!("lv-{who}-{}-{}", Spot::Folder(id).write(), now.id()), false);
            }))
    }).collect();
    popup::list(t, "Folder").w(260.0).child(col().key("af-list").w_full().max_h(340.0).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(col().w_full().children(rows)))
}

// Connecting.

fn show(s: &mut App, who: &str, tx: &mut Tx) {
    over::open(s, Over::Connect(who.into(), None), None, tx);
    tx.focus_when_shown("connect-go", true);
}

fn connect(s: &mut App, id: &str, tx: &mut Tx) {
    // It is set up already, and only has to be let in again.
    if KNOWN.iter().all(|k| k.0 != id) {
        s.connect_agent(id, "");
        let words = format!("{} is connected", s.agents.name(id));
        s.say(words, None, tx);
        return;
    }
    show(s, id, tx);
}

fn write_it(s: &mut App, id: &str) -> Result<(), String> {
    let home = s.agents.home.clone().ok_or("Your home folder can\u{2019}t be found")?;
    setup::add(id, &home, &program(s))
}

fn add(s: &mut App, id: &str, tx: &mut Tx) {
    if let Err(e) = write_it(s, id) {
        s.over = Some(Over::Connect(id.into(), Some(e)));
        return;
    }
    over::close(s, tx);
    let name = KNOWN.iter().find(|k| k.0 == id).map_or(id, |k| k.1).to_owned();
    s.connect_agent(id, &name);
    super::open(s, Tab::Who, tx);
    s.say_for(format!("{name} is connected. Choose what it may do"), None, 6.0, tx);
}

fn disconnect(s: &mut App, id: &str, tx: &mut Tx) {
    if far::is(id) {
        return key::disconnect(s, id, tx);
    }
    let name = s.agents.name(id).to_owned();
    if let Some(a) = s.agents.all.iter_mut().find(|a| a.id == id) {
        a.on = false;
    }
    s.pause_agents(s.agents.paused);
    let gone = s.agents.home.clone().map_or(Ok(()), |h| setup::drop(id, &h));
    match gone {
        Ok(()) => s.say(format!("{name} disconnected"), Some(Undo::Connected(id.into())), tx),
        // It isn't let in, whatever its settings say.
        Err(e) => s.say_for(format!("{name} can\u{2019}t use Sandstone any more. {e}"), Some(Undo::Connected(id.into())), 12.0, tx),
    }
}

/// Undo of [`disconnect`], with everything it was allowed.
pub fn reconnect(s: &mut App, id: &str, tx: &mut Tx) {
    s.connect_agent(id, "");
    if !setup::places(id, std::path::Path::new("")).is_empty() && let Err(e) = write_it(s, id) {
        s.say_for(e, None, 12.0, tx);
    }
}

pub fn connect_window(s: &App, t: Theme, id: &str, trouble: Option<&str>, win: (f32, f32)) -> El {
    let other = KNOWN.iter().all(|k| k.0 != id) || id == "mcp";
    let on = s.agents.get(id).is_some_and(|a| a.on);
    let name = if other { "another agent" } else { KNOWN.iter().find(|k| k.0 == id).map_or(id, |k| k.2) };
    let w = 520.0_f32.min(win.0 - 40.0);
    let boxed = |words: String| el().w_full().px(16.0).py(14.0).mt(12.0).radius(10.0).fill(t.wash).border(1.0, t.hair)
        .child(text(words).font(theme::UI_CODE).color(t.ink).w_full().wrap());
    let said = |words: String| text(words).font(theme::UI).color(t.soft).w_full().wrap().pt(6.0);
    let (tall, body, go) = if other {
        let line = format!("{} mcp", quoted(&program(s)));
        let copy = line.clone();
        let body = col().w_full()
            .child(said("Any agent on this computer that speaks MCP can connect. Give it this command to start, and it shows up here with its first call.".into()))
            .child(row().w_full().pl(16.0).pr(8.0).py(8.0).mt(14.0).gap(10.0).items_center().radius(10.0).fill(t.wash).border(1.0, t.hair)
                .child(text(line).font(theme::UI_CODE).color(t.ink).grow(1.0).min_w(0.0).wrap())
                .child(ui::outline(t, "copy-command", "Copy").on_press(move |s: &mut App, tx: &mut Tx| {
                    tx.copy(copy.clone());
                    s.say("Copied", None, tx);
                })));
        (478.0, body, ui::primary(t, "connect-go", "Done").on_press(over::close))
    } else {
        let home = s.agents.home.clone().unwrap_or_default();
        let files = setup::places(id, &home);
        let names = files.iter().map(|p| setup::short(&p.file, &home)).collect::<Vec<_>>().join(" and ");
        let entry = files.first().map(|p| setup::shown(p, id, &program(s))).unwrap_or_default();
        let lines = entry.lines().map(|l| (l.chars().count() as f32 * 7.9 / (w - 84.0)).ceil().max(1.0)).sum::<f32>();
        let short = KNOWN.iter().find(|k| k.0 == id).map_or(id, |k| k.1);
        let words = if on { format!("This entry is in {names}.") } else { format!("This adds one entry to {names} and changes nothing else there. If {short} is open, start it again afterwards.") };
        let body = col().w_full().child(said(words)).child(boxed(entry))
            .children(trouble.map(|e| text(e.to_owned()).font(theme::UI).color(t.red).w_full().wrap().pt(10.0).role("alert")));
        let to = id.to_owned();
        let go = if on { ui::primary(t, "connect-go", "Done").on_press(over::close) } else {
            ui::primary(t, "connect-go", "Add it for me").on_press(move |s: &mut App, tx: &mut Tx| add(s, &to, tx))
        };
        (if on { 408.0 } else { 432.0 } + lines * 21.0 + if trouble.is_some() { 44.0 } else { 0.0 } + if files.len() > 1 { 20.0 } else { 0.0 }, body, go)
    };
    let may = |i: &'static rune::Icon, name: &'static str, words: &'static str, last: bool| {
        row().w_full().py(10.0).gap(13.0).items_start().border_sides([0.0, 0.0, if last { 0.0 } else { 1.0 }, 0.0], t.hair)
            .child(el().pt(2.0).child(icon(i, 18.0).color(t.soft)))
            .child(col().grow(1.0).min_w(0.0).child(text(name).font(theme::UI_ON).color(t.ink)).child(text(words).font(theme::UI).color(t.soft).w_full().wrap()))
    };
    let title = if on { format!("{} is connected", s.agents.name(id)) } else { format!("Connect {name}") };
    let close = (!on && !other).then(|| ui::plain(t, "not-now", "Not now").h(36.0).on_press(over::close));
    let page = col().w_full().px(26.0).pt(26.0).pb(8.0)
        .child(row().gap(12.0).items_center().pb(18.0).child(badge(id, true, t)).child(row().gap(5.0).children((0..5).map(|_| apps::dot(t.line, 4.0)))).child(icon(&logos::SANDSTONE, 44.0)))
        .child(text(title.clone()).font(theme::UI_PAGE).color(t.ink).w_full().wrap()).child(body)
        .child(ui::label(t, if on { "What it may do" } else { "What it may do to start with" }).pt(20.0))
        .child(if on { may(&icons::SHIELD, "What you chose", "For each space, and for folders with their own choice", false) } else { may(&icons::SHIELD, "Nothing yet", "You choose a space, and whether it may read, ask or change", false) })
        .child(may(&icons::PEOPLE, "Never", "Share, invite, publish, pay, or empty the Trash", true));
    let body = col().child(ui::scroll("connect-scroll", page))
        .child(row().w_full().px(26.0).pt(12.0).pb(24.0).gap(6.0).justify_end().children(close).child(go.h(36.0)));
    ui::window(t, win, (520.0, tall), true, &title, body)
}

/// A path with spaces, as a terminal takes it.
fn quoted(p: &str) -> String {
    if p.contains(' ') { format!("\"{p}\"") } else { p.into() }
}

// What they can do.

fn actions(s: &App, t: Theme, w: f32) -> El {
    let part = |logo: &'static rune::Icon, name: &'static str, some: Vec<&'static Tool>| {
        let n = some.len();
        col().w_full()
            .child(row().w_full().pt(28.0).pb(10.0).gap(10.0).items_center().child(icon(logo, 22.0)).child(text(name).font(theme::UI_PART_SMALL).color(t.ink)).child(text(n.to_string()).font(theme::UI).color(t.soft)))
            .children(some.into_iter().map(|a| action(s, t, a, w)))
    };
    col().w_full().child(about(t, "What agents can do in the folders you allow. Each app you add has actions of its own."))
        .child(part(&logos::SANDSTONE, "Notes and folders", acts::ALL.iter().filter(|a| a.app.is_none() && !a.of_projects()).collect()))
        .child(part(&logos::SANDSTONE, "Projects and templates", acts::ALL.iter().filter(|a| a.of_projects()).collect()))
        .children(s.my_apps().map(|app| part(app.logo, app.name, acts::ALL.iter().filter(|a| a.app == Some(app.id)).collect())))
}

fn action(s: &App, t: Theme, a: &'static Tool, w: f32) -> El {
    let (i, does, c) = if a.changes { (&icons::PEN, "Changes", t.ink) } else { (&icons::EYE, "Reads", t.soft) };
    let wide = w > 640.0;
    let keys = s.keys.caps(a.id);
    row().key(format!("act-{}", a.id)).w_full().py(10.0).gap(16.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.hair)
        .child(col().grow(1.0).min_w(0.0).child(text(a.name).font(theme::UI_ON).color(t.ink)).child(text(a.line).font(theme::UI_SMALL).color(t.soft).w_full().wrap()))
        .children(wide.then(|| text(a.id).font(theme::UI_CODE).color(t.soft).w(136.0)))
        .child(row().w(92.0).gap(7.0).items_center().child(icon(i, 15.0).color(c)).child(text(does).font(theme::UI).color(c)))
        .children(wide.then(|| row().w(78.0).justify_end().child(ui::caps(t, &keys))))
}

// What they did.

fn list(s: &App, t: Theme, w: f32) -> El {
    if s.agents.did.is_empty() {
        return about(t, "Nothing yet. Everything an agent reads or changes is listed here for 30 days, and you can undo each change.");
    }
    let today = when::today(s.offset);
    let mut last = None;
    let mut all = col().w_full();
    for d in &s.agents.did {
        let day = (d.at + s.offset).div_euclid(86_400);
        if last != Some(day) {
            let name = match today - day { 0 => "Today".into(), 1 => "Yesterday".into(), _ => when::day_words(day, today) };
            all = all.child(text(name).font(theme::UI_LABEL).color(t.soft).pt(if last.is_some() { 26.0 } else { 20.0 }).pb(8.0));
            last = Some(day);
        }
        all = all.child(did(s, t, d, w));
    }
    col().w_full().child(about(t, "What agents read and changed in the last 30 days. Undo takes back the whole step.")).child(all)
}

fn did(s: &App, t: Theme, d: &Did, w: f32) -> El {
    let id = d.id;
    let place = if d.place.is_empty() { s.agents.name(&d.who).to_owned() } else { format!("{} in {}", s.agents.name(&d.who), d.place) };
    let (words, c) = d.no.as_ref().map_or((place, t.soft), |no| (no.clone(), t.red));
    let end = match d.back {
        Back::Can => Some(ui::outline(t, format!("undo-{id}"), "Undo").w(78.0).on_press(move |s: &mut App| super::take_back(s, id))),
        Back::Undone => Some(el().h(32.0).w(78.0).center().child(text("Undone").font(theme::UI).color(t.soft))),
        Back::None => (w > 520.0).then(|| el().w(78.0)),
    };
    row().key(format!("did-{id}")).w_full().py(12.0).gap(14.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.hair)
        .child(badge(s.agents.kind(&d.who), false, t))
        .child(col().grow(1.0).min_w(0.0).child(text(d.words.clone()).font(theme::UI_ON).color(t.ink).w_full().max_lines(2)).child(text(words).font(theme::UI_SMALL).color(c).w_full().wrap()))
        .child(ui::small(t, time(s, d.at))).children(end)
}

// The card in the corner.

pub fn card(s: &App, t: Theme, win: (f32, f32)) -> Option<El> {
    let a = s.agents.asks.first()?;
    let w = if t.phone { win.0 - 16.0 - t.room.left - t.room.right } else { 400.0_f32.min(win.0 - 28.0) };
    let name = s.agents.name(&a.who).to_owned();
    let title = format!("{name} wants to {}", a.wants);
    let changed = |words: &str, c: Color, gone: bool| {
        let n = words.len();
        let x = text(words.to_owned()).font(theme::UI).color(t.ink).w_full().wrap();
        el().w_full().px(8.0).py(5.0).radius(6.0).fill(c.alpha(if gone { 0.1 } else { 0.14 })).label(format!("{} {words}", if gone { "Goes:" } else { "Comes:" }))
            .child(if gone { x.strike(0, n, Some(t.red.alpha(0.6))) } else { x })
    };
    let one = |l: &Line| match l {
        Line::Added(x) => changed(x, t.green, false),
        Line::Gone(x) => changed(x, t.red, true),
        Line::More(n) => el().w_full().px(8.0).py(7.0).child(text(format!("{n} more")).font(theme::UI).color(t.soft)),
        Line::Row(x, y) => pair(t, x, row().gap(7.0).items_center().child(text(y.clone()).font(theme::UI).color(t.soft).max_w(180.0).truncate())),
        Line::Card(x, from, to, name) => pair(t, x, row().gap(7.0).items_center()
            .children(from.map(|f| stage::ring(f, 14.0, t))).children(from.map(|_| icon(&icons::RIGHT, 14.0).color(t.soft)))
            .child(stage::ring(*to, 14.0, t)).child(text(name.clone()).font(theme::UI).color(t.soft).max_w(140.0).truncate())),
    };
    // The server asks each time for one that is elsewhere, and a yes there is for a place and not for these words.
    let there = matches!(a.answer, super::To::There(_));
    let while_ = there.then(|| text(format!("If you allow it, {name} can change {} for ten minutes.", if a.spots.len() == 1 { a.place.clone() } else { format!("these {} folders", a.spots.len()) }))
        .font(theme::UI_SMALL).color(t.soft).w_full().wrap().pt(12.0));
    let once = (a.spots.len() == 1 && !there).then(|| {
        let b = el().size(16.0, 16.0).radius(5.0).center();
        let b = if a.always { b.fill(t.ink).child(icon(&icons::CHECK, 12.0).color(t.paper)) } else { b.border(1.5, t.soft) };
        let place = a.spots[0].1.map_or_else(|| if s.spaces.is_empty() { "your notes".to_owned() } else { s.space_name(a.spots[0].0).to_owned() }, |f| s.folder_name(Some(f)).to_owned());
        let words = format!("Don\u{2019}t ask again for this in {place}");
        row().key("ask-always").w_full().min_h(t.tap(20.0)).mt(12.0).gap(10.0).items_center().radius(6.0).role("checkbox").label(words.clone()).checked(a.always).cursor(Cursor::Pointer)
            .focusable(true).focus_ring(2.0, 2.0, t.ink).preserve_focus_on_press(true).on_press(|s: &mut App| if let Some(a) = s.agents.asks.first_mut() { a.always = !a.always })
            .child(b).child(text(words).font(theme::UI).color(t.soft).grow(1.0).min_w(0.0).max_lines(2))
    });
    let more = s.agents.asks.len() - 1;
    let body = col().key("ask").instant_changes().w(w).px(16.0).py(16.0).radius(16.0).fill(t.lift).border(1.0, if t.dark { t.line } else { t.hair })
        .shadow(3.0, 10.0, Color::BLACK.alpha(if t.dark { 0.4 } else { 0.08 })).shadow(18.0, 48.0, Color::BLACK.alpha(if t.dark { 0.6 } else { 0.2 }))
        .role("dialog").label(title.clone())
        .child(row().w_full().gap(12.0).items_center().child(badge(s.agents.kind(&a.who), false, t))
            .child(col().grow(1.0).min_w(0.0).child(text(title).font(theme::UI_PART_SMALL).color(t.ink).w_full().max_lines(2)).child(text(a.place.clone()).font(theme::UI_SMALL).color(t.soft).w_full().truncate())))
        .children((!a.why.is_empty()).then(|| text(a.why.clone()).font(theme::UI).color(t.soft).w_full().wrap().max_lines(5).pt(12.0)))
        .children((!a.show.is_empty()).then(|| col().key("ask-show").w_full().mt(12.0).max_h(230.0_f32.min(win.1 - 280.0).max(60.0)).radius(10.0).border(1.0, t.line)
            .scroll(rune::ScrollSpec { stick_bottom: false }).child(col().w_full().px(6.0).py(6.0).gap(3.0).children(a.show.iter().map(one)))))
        .children(once).children(while_)
        .child(row().w_full().pt(14.0).gap(6.0).items_center()
            .children((!t.phone || more > 0).then(|| ui::small(t, if more > 0 { format!("{more} more after this") } else { String::new() }).grow(1.0)))
            .child((if t.phone { ui::outline(t, "ask-no", "Don\u{2019}t allow").grow(1.0).flex_basis(0.0) } else { ui::plain(t, "ask-no", "Don\u{2019}t allow") }).preserve_focus_on_press(true).on_press(|s: &mut App, tx: &mut Tx| super::answer(s, false, tx)))
            .child((if t.phone { ui::primary(t, "ask-yes", "Allow").grow(1.0).flex_basis(0.0) } else { ui::primary(t, "ask-yes", "Allow") }).preserve_focus_on_press(true).on_press(|s: &mut App, tx: &mut Tx| super::answer(s, true, tx))));
    let body = {
        let edge = if t.phone { 8.0 } else { 22.0 };
        let (x, y) = (edge + t.room.right, edge + t.room.bottom);
        body.anchored_rect([win.0 - x, win.1 - y, 0.0, 0.0], Side::Top, Align::End, 0.0)
    };
    Some(if s.over.is_some() { body.anchored_scope("window") } else if s.menu.is_some() { body.anchored_scope("menu") } else { body })
}

fn pair(t: Theme, name: &str, end: El) -> El {
    row().w_full().min_h(32.0).px(8.0).gap(12.0).items_center().child(text(name.to_owned()).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).truncate()).child(end)
}

/// What the foot of the sidebar says while one of them is at work.
pub fn busy(s: &App, t: Theme) -> Option<El> {
    let b = s.agents.busy.as_ref()?;
    let words = format!("{} is {}", s.agents.name(&b.who), if b.changes { "working" } else { "reading" });
    Some(row().key("ag-busy").grow(1.0).min_w(0.0).gap(8.0).items_center().role("status").label(words.clone()).child(glyph(s.agents.kind(&b.who), 14.0, t))
        .child(text(words).font(theme::UI_SMALL).color(t.soft).min_w(0.0).truncate()))
}

/// The button there, with a dot while agents may come in.
pub fn plug(s: &App, t: Theme) -> El {
    let on = !s.agents.paused && s.agents.on().next().is_some();
    let here = s.apps.page == apps::Page::Agents;
    let b = lit(tool("agents", &icons::PLUG, "Agents", t), here, t).help_keys(s.keys.caps("go_agents")).on_press(|s: &mut App, tx: &mut Tx| super::open(s, Tab::Who, tx));
    if on { b.child(el().absolute(18.0, 4.0).size(8.0, 8.0).radius(4.0).fill(t.green).border(1.5, t.bg)) } else { b }
}
