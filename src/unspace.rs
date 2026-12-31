//! A space goes, and all that is in it with it or to another one.
use crate::app::App;
use crate::apps::canvas::{self, Canvas, Thing};
use crate::library::{Scope, Undo};
use crate::popup::{self, At, Menu};
use crate::spaces::{self, Space, Within};
use crate::store::{Folder, Head, Write};
use crate::theme::{self, Theme};
use crate::{icons, menu, trash, when};
use crate::ui::SoftEdge;
use rune::{El, Tx, col, row, text};

/// All that went, as it was.
#[derive(Clone, Debug)]
pub struct Wiped {
    space: Space,
    /// Its private folders.
    inner: Vec<Space>,
    folders: Vec<Folder>,
    sections: Vec<Folder>,
    notes: Vec<Head>,
    canvases: Vec<(Canvas, Vec<Thing>)>,
    within: Within,
    scope: Scope,
    open: Option<u64>,
}

/// How much is in a space: notes, folders and canvases. What is in its Trash already doesn't count.
fn count(s: &App, id: u64) -> [usize; 3] {
    let id = Some(id);
    [
        s.notes.iter().filter(|h| s.around(h.space) == id && h.trashed.is_none()).count(),
        s.folders.iter().chain(&s.sections).filter(|f| s.around(f.space) == id).count(),
        s.apps.canvas.all.iter().filter(|c| c.space == id).count(),
    ]
}

/// Asks what happens to what is in it. One with nothing in it just goes.
pub fn ask(s: &mut App, id: u64, at: At, tx: &mut Tx) {
    if count(s, id) == [0; 3] { s.wipe_space(id, tx) } else { popup::open(s, Menu::Unspace { space: id, at }, tx) }
}

/// "90 notes, 12 folders and 2 canvases"
fn words(n: [usize; 3]) -> String {
    let all: Vec<String> = [("note", "notes"), ("folder", "folders"), ("canvas", "canvases")].iter().zip(n).filter(|x| x.1 > 0)
        .map(|((one, more), n)| format!("{} {}", crate::side::thousands(n), if n == 1 { one } else { more })).collect();
    match &all[..] {
        [a, b, c] => format!("{a}, {b} and {c}"),
        all => all.join(" and "),
    }
}

pub fn menu(s: &App, t: Theme, id: u64) -> Option<El> {
    let name = s.spaces.iter().find(|x| x.id == id)?.name.clone();
    let n = count(s, id);
    let say = |w: String| text(w).font(t.ui_small()).color(t.soft).w_full().wrap().px(9.0);
    let others = s.others_in(Some(id));
    let shared = (others > 0).then(|| say(format!("This removes it for {} too.", if others == 1 { "the other person in it".to_owned() } else { format!("the {others} others in it") })));
    let mut last = if n[0] > 0 { format!("Notes stay in Trash for {} days.", trash::DAYS) } else { String::new() };
    if n[2] > 0 {
        if !last.is_empty() { last.push(' ') }
        last += if n[2] == 1 { "The canvas is deleted forever." } else { "Canvases are deleted forever." };
    }
    let homes = s.all_spaces().filter(|x| *x != Some(id) && s.may_add(*x, None)).enumerate().map(|(i, to)| {
        row().key(format!("move{i}")).w_full().h(t.row(32.0)).pl(7.0).pr(9.0).gap(8.0).items_center().radius(8.0).hover_fill(t.chosen).press_fill(t.line)
            .role("menuitem").label(format!("Move everything to {}", s.space_name(to))).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                s.remove_space(id, to, tx);
            })
            .child(spaces::mark(s, t, Within::Only(to)))
            .child(text(s.space_name(to).to_owned()).font(t.ui()).color(t.ink).grow(1.0).min_w(0.0).truncate())
    });
    Some(popup::list(t, "Remove space").w(300.0)
        .child(text(format!("Remove {name}?")).font(theme::UI_STRONG).color(t.ink).w_full().wrap().px(9.0).pt(8.0).pb(3.0))
        .child(say(format!("{} in it.", words(n))))
        .children(shared)
        .child(menu::line(t).mt(6.0))
        .child(text("Move everything to").font(theme::UI_SMALL).color(t.soft).px(9.0).pt(4.0).pb(2.0))
        .child(col().key("homes").w_full().max_h(t.most(224.0)).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(col().w_full().children(homes)))
        .child(menu::line(t))
        .child(popup::red("m-wipe", &icons::TRASH, "Delete everything", t, move |s, tx| s.wipe_space(id, tx)))
        .children((!last.is_empty()).then(|| say(last).pb(8.0))))
}

impl App {
    /// The space goes with everything in it. Its notes are in the Trash of Personal then.
    pub fn wipe_space(&mut self, id: u64, tx: &mut Tx) {
        let Some(at) = self.spaces.iter().position(|x| x.id == id) else { return };
        let own = Some(id);
        let inner: Vec<Space> = self.private_in(id).cloned().collect();
        let theirs: std::collections::HashSet<spaces::Id> = inner.iter().map(|x| Some(x.id)).chain([own]).collect();
        let n = count(self, id);
        let (within, scope) = (self.within, self.scope);
        let ids: Vec<u64> = self.apps.canvas.all.iter().filter(|c| theirs.contains(&c.space)).map(|c| c.id).collect();
        let hand = self.saver.hand();
        let mut canvases = Vec::new();
        for c in ids {
            let Ok(things) = hand.things(c) else {
                return self.say("Nothing was removed, because a canvas could not be read", None, tx);
            };
            canvases.extend(self.apps.canvas.all.iter().find(|x| x.id == c).map(|x| (x.clone(), things)));
        }
        let now = when::now();
        let notes = self.place_many(|h| theirs.contains(&h.space), |h| {
            (h.space, h.folder) = (None, None);
            h.trashed.get_or_insert(now);
        });
        let take = |all: &mut Vec<Folder>| { let (gone, stay) = std::mem::take(all).into_iter().partition(|f| theirs.contains(&f.space)); *all = stay; gone };
        let (folders, sections): (Vec<Folder>, Vec<Folder>) = (take(&mut self.folders), take(&mut self.sections));
        for f in folders.iter().chain(&sections) {
            self.saver.write(Write::DropFolder(f.id));
        }
        self.picks.ids.retain(|x| !folders.iter().any(|f| f.id == *x));
        self.apps.canvas.all.retain(|c| !theirs.contains(&c.space));
        for (c, _) in &canvases {
            self.apps.canvas.shown.remove(&c.id);
            self.saver.write(Write::DropCanvas(c.id));
        }
        self.drop_private(id);
        let space = self.spaces.remove(at);
        self.saver.write(Write::DropSpace(id));
        self.step_out(id, None);
        if let Scope::Folder(f) = self.scope && self.folder(f).is_none() { self.scope = Scope::All }
        self.relist();
        canvas::touched(self);
        let open = self.open.as_ref().map(|h| h.id).filter(|id| notes.iter().any(|h| h.id == *id && h.trashed.is_none()));
        if open.is_some() { self.show_first() }
        let words = match n[0] {
            0 if n == [0; 3] => format!("{} removed", space.name),
            0 => format!("{} deleted", space.name),
            n => format!("{} deleted. {} {} in Trash", space.name, crate::tags::many(n), if n == 1 { "is" } else { "are" }),
        };
        self.say(words, Some(Undo::Wiped(Box::new(Wiped { space, inner, folders, sections, notes, canvases, within, scope, open }))), tx);
    }

    pub(crate) fn unwipe(&mut self, w: Wiped) {
        // Somebody else may have made it again meanwhile, and then it is there already.
        self.spaces.retain(|x| x.id != w.space.id);
        self.saver.write(Write::Space(w.space.clone()));
        self.spaces.push(w.space);
        self.spaces.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.id.cmp(&b.id)));
        self.keep_private(w.inner);
        for x in w.sections {
            self.restore_section(x);
        }
        // Those around others first, so that each finds the one it was in.
        let mut left = w.folders;
        while !left.is_empty() {
            let i = left.iter().position(|f| !left.iter().any(|x| Some(x.id) == f.parent)).unwrap_or(0);
            let f = left.remove(i);
            self.folders.retain(|x| x.id != f.id);
            self.folders.push(f.clone());
            self.saver.write(Write::Folder(f));
        }
        self.sort_folders();
        let was: std::collections::HashMap<u64, Head> = w.notes.into_iter().map(|h| (h.id, h)).collect();
        self.place_many(|h| was.contains_key(&h.id), |h| {
            let w = &was[&h.id];
            (h.space, h.folder, h.trashed) = (w.space, w.folder, w.trashed);
        });
        for (c, things) in w.canvases {
            self.put_canvas(c, things);
        }
        if self.within != w.within { self.change_within(w.within) }
        self.scope = w.scope;
        self.relist();
        canvas::touched(self);
        if let Some(id) = w.open { self.show_note(id) }
    }
}
