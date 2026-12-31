//! What people write about how a project goes: On track, At risk or Blocked, and a few sentences. Each is a note in the
//! project, so it can be commented on, and is in the search. The page of the project has the last one on top.

use rune::{El, Key, TextEdit, Tx, col, el, row, text, text_input};

use crate::app::App;
use crate::apps::dot;
use crate::doc::{Changes, Data, Kind, new_id};
use crate::over::{self, Over};
use crate::project::{HEALTH, Health, Update};
use crate::store::{Head, Save};
use crate::theme::{self, Theme};
use crate::{people, ui, when};

/// What is being written. It stays when the window closes.
#[derive(Default)]
pub struct Draft {
    folder: u64,
    health: Option<Health>,
    pub words: TextEdit,
    all: bool,
}

pub fn may(s: &App, folder: u64) -> bool {
    s.folder(folder).is_some_and(|f| f.project.is_some() && s.may_add(f.space, Some(folder)))
}

pub fn open(s: &mut App, folder: u64, tx: &mut Tx) {
    if !may(s, folder) { return s.refuse() }
    let now = s.folder(folder).and_then(|f| f.project).filter(|h| *h != Health::Unsaid);
    let d = &mut s.apps.projects.draft;
    if d.folder != folder { *d = Draft { folder, ..Draft::default() } }
    if d.health.is_none() || d.words.text.trim().is_empty() { d.health = now }
    over::open(s, Over::Update, Some("update-words"), tx);
}

/// Those of a project, the last one first.
pub fn of(s: &App, folder: u64) -> Vec<(&Head, Update)> {
    let mut all: Vec<(&Head, Update)> = s.notes_in(Some(folder)).filter_map(|h| Some((h, h.update?))).collect();
    all.sort_by_key(|(h, u)| (std::cmp::Reverse(u.at), h.id));
    all
}

fn ready(d: &Draft) -> bool {
    d.health.is_some() && !d.words.text.trim().is_empty()
}

fn post(s: &mut App, tx: &mut Tx) {
    let d = &s.apps.projects.draft;
    let (folder, words) = (d.folder, d.words.text.trim().to_owned());
    let Some(health) = d.health.filter(|_| ready(d)) else { return };
    if !may(s, folder) { return s.refuse() }
    let Some(space) = s.folder(folder).map(|f| f.space) else { return };
    let head = Head { preview: first(&words), ..head(s, space, folder, health) };
    let written = std::iter::once((Data::new(Kind::Title, head.title.clone()), 0.0)).chain(words.lines().filter(|l| !l.trim().is_empty()).enumerate().map(|(i, l)| (Data::new(Kind::Text, l.trim_end()), i as f64 + 1.0))).collect();
    s.notes.insert(0, head.clone());
    s.saver.save(Save { head, changes: Changes { written, removed: Vec::new() } });
    s.saver.index();
    if s.folder(folder).is_some_and(|f| f.project != Some(health) && s.may_change_folder(f)) { s.change_folder(folder, |f| f.project = Some(health)) }
    s.apps.projects.draft = Draft::default();
    s.relist();
    over::close(s, tx);
    s.say("Update posted", None, tx);
}

/// The note that a new one is.
pub(crate) fn head(s: &App, space: crate::spaces::Id, folder: u64, health: Health) -> Head {
    let now = when::now();
    let title = format!("Update, {}", when::day_words(when::today(s.offset), when::today(s.offset) - 400));
    Head { id: new_id(), title, created: now, edited: now, space, folder: Some(folder), update: Some(Update { health, by: s.me().map_or(0, |m| m.id), at: now }), ..Head::default() }
}

/// As much of it as the preview of a note has.
fn first(words: &str) -> String {
    let mut out = String::new();
    for w in words.split_whitespace() {
        if out.len() + w.len() > 160 { break }
        if !out.is_empty() { out.push(' ') }
        out.push_str(w);
    }
    out
}

/// The names of those who hear of it.
fn hear(s: &App, folder: u64) -> Vec<String> {
    let Some(f) = s.folder(folder) else { return Vec::new() };
    crate::project::company(s, f).into_iter().filter(|x| !s.is_me(x.0)).map(|x| s.called(x.0)).collect()
}

/// How it goes, to choose one of.
pub fn chip(t: Theme, key: &str, h: Health, on: bool) -> El {
    row().key(format!("{key}{}", h.write())).h(t.tall(30.0)).px(if t.phone { 14.0 } else { 12.0 }).gap(7.0).items_center().radius(8.0).border(1.0, if on { t.ink } else { t.line })
        .child(dot(h.color(t), 8.0)).child(text(h.name()).font(if on { theme::UI_ON } else { theme::UI }).color(if on { t.ink } else { t.soft }))
}

pub fn window(s: &App, t: Theme, win: (f32, f32)) -> El {
    let d = &s.apps.projects.draft;
    let pad = if t.phone { 20.0 } else { 26.0 };
    let hint = "What was done, what comes next, and what is in the way";
    let kinds = row().w_full().gap(8.0).flex_wrap().role("radiogroup").label("How is it going?").children(HEALTH.into_iter().map(|h| {
        let on = d.health == Some(h);
        chip(t, "say-", h, on).hover_fill(t.wash).cursor(rune::Cursor::Pointer).role("radio").label(h.name()).checked(on).focusable(true).focus_ring(2.0, 1.0, t.ink)
            .preserve_focus_on_press(true).on_press(move |s: &mut App| s.apps.projects.draft.health = Some(h))
    }));
    let words = text_input(&d.words, theme::UI_LINE).key("update-words").w_full().min_h(132.0).color(t.ink).caret(t.accent, t.selection).placeholder(hint, t.soft).label(hint)
        .return_inserts_newline(true).on_edit(|s: &mut App| &mut s.apps.projects.draft.words)
        .on_input_key(|s: &mut App, ev, tx| { let go = ev.key == Key::Enter && ev.mods.cmd; if go { post(s, tx) } go });
    let words = el().w_full().radius(10.0).border(1.0, if d.words.focused { t.soft } else { t.line })
        .child(col().key("update-scroll").w_full().max_h(260.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(el().w_full().px(13.0).py(11.0).child(words)));
    let who = hear(s, d.folder);
    let says = if who.is_empty() { "It becomes a note in this project.".to_owned() } else { format!("{} will see it in Notifications.", crate::project::both(&who)) };
    let go = ui::primary(t, "update-go", "Post update").opacity(if ready(d) { 1.0 } else { 0.5 }).on_press(post);
    let go = if t.phone { go } else { go.help("Post update").help_keys(crate::keys::caps("mod+enter")) };
    let part = |w: &'static str| text(w).font(theme::UI_ON).color(t.ink);
    let page = col().w_full().px(pad).pt(if t.phone { 20.0 } else { 26.0 }).pb(pad).gap(10.0)
        .child(col().w_full().gap(4.0).child(text("Write an update").font(theme::UI_PAGE).color(t.ink).pr(30.0))
            .child(text(s.folder_name(Some(d.folder)).to_owned()).font(theme::UI).color(t.soft).w_full().truncate()))
        .child(part("How is it going?").pt(6.0)).child(kinds)
        .child(part("What is new?").pt(8.0)).child(words)
        .child(row().w_full().pt(6.0).gap(14.0).items_center().child(ui::small(t, says).grow(1.0).min_w(0.0).wrap()).child(go));
    ui::window_around(t, win, 500.0, "Write an update", page)
}

/// With dots when there is more in the note.
fn said(h: &Head) -> String {
    let p = h.preview.trim_end();
    if p.len() > 140 && !p.ends_with(['.', '!', '?', ':']) { format!("{p}\u{2026}") } else { p.to_owned() }
}

/// One of them on the page of its project.
fn one(s: &App, t: Theme, h: &Head, u: Update, lines: usize) -> El {
    let id = h.id;
    let now = when::now();
    let r = row().key(format!("update{id:x}")).w_full().px(14.0).py(12.0).gap(12.0).items_start().radius(10.0).border(1.0, t.line).hover_fill(t.wash).cursor(rune::Cursor::Pointer)
        .role("button").label(format!("Update, {}", u.health.name())).focusable(true).focus_ring(2.0, 0.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| s.look_into(id, tx));
    let top = row().w_full().h(24.0).gap(8.0).items_center()
        .children((u.by != 0).then(|| text(s.called(u.by)).font(theme::UI_STRONG).color(t.ink).min_w(0.0).shrink().truncate()))
        .child(text(when::short(u.at, now, s.offset)).font(theme::UI_SMALL).color(t.soft).shrink_by(0.0)).child(el().grow(1.0))
        .child(row().gap(6.0).items_center().shrink_by(0.0).child(dot(u.health.color(t), 8.0)).child(text(u.health.name()).font(theme::UI).color(t.ink)));
    r.children((u.by != 0).then(|| people::mark(s, u.by, 24.0)))
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(top).child(text(said(h)).font(theme::UI_LINE).color(t.ink).w_full().wrap().max_lines(lines)))
}

/// The last one, and all others when somebody asks.
pub fn part(s: &App, t: Theme, folder: u64) -> Option<El> {
    let all = of(s, folder);
    let (h, u) = *all.first()?;
    let (n, open) = (all.len(), s.apps.projects.draft.all);
    let head = row().w_full().pt(26.0).pb(8.0).items_center().child(text(if n > 1 && open { "Updates" } else { "Latest update" }).font(theme::UI_PART).color(t.ink).role("heading").grow(1.0))
        .children((n > 1).then(|| ui::plain(t, "all-updates", &if open { "Show only the latest".to_owned() } else { format!("Show all {n}") }).expanded(open).mr(-12.0)
            .on_press(|s: &mut App| s.apps.projects.draft.all ^= true)));
    Some(col().w_full().child(head).child(col().w_full().gap(8.0).child(one(s, t, h, u, 6)).children(all.iter().skip(1).take(if open { 100 } else { 0 }).map(|(h, u)| one(s, t, h, *u, 4)))))
}

/// For pictures and tests.
pub(crate) fn sample(s: &mut App, folder: u64, health: Health, words: &str) {
    s.apps.projects.draft = Draft { folder, health: Some(health), words: TextEdit::new(words), all: false };
    s.over = Some(Over::Update);
}
