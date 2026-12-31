//! A thought written down without leaving what you were doing. In the app it is a box over the window. From
//! another app it is a small window of its own, asked for with `sandstone --quick`, or with the keys on a Mac.
//!
//! What was typed is never thrown away: closing the box keeps it for the next time, closing the app makes it a note.

use rune::{Color, El, Key, SharedWindowSpec, TextEdit, Tx, WindowOptions, col, el, row, text, text_input};

use crate::app::App;
use crate::doc::{Data, Doc, Kind, new_id};
use crate::store::{Head, Save};
use crate::theme::{self, Theme};
use crate::{clip, editor, ui, when};

pub const WINDOW: &str = "quick";
const SIZE: (f32, f32) = (560.0, 200.0);

#[derive(Default)]
pub struct Quick {
    pub edit: TextEdit,
    /// The box over the app is there.
    pub here: bool,
    /// The window of its own is.
    pub out: bool,
}

pub fn open(s: &mut App, tx: &mut Tx) {
    if s.quick.here {
        return close(s, tx);
    }
    editor::let_go(s);
    (s.menu, s.find, s.over, s.drawer) = (None, None, None, false);
    s.quick.here = true;
    s.quick.edit.focused = true;
    tx.focus_when_shown("quick", false);
}

/// In a window of its own, over whatever app is there.
pub fn open_out(s: &mut App, tx: &mut Tx) {
    if s.quick.out {
        return tx.focus_window(WINDOW);
    }
    s.quick.here = false;
    s.quick.out = true;
    s.quick.edit.focused = true;
    tx.open_shared_window(SharedWindowSpec::new(WINDOW, "Quick note", SIZE, |s: &App, cx| {
        s.system_dark.set(cx.system_dark());
        cx.press_on_return();
        cx.press_cursor(rune::Cursor::Pointer);
        let t = s.theme();
        body(s, t).w_full().h_full().fill(t.lift).border(1.0, t.line)
    }).options(WindowOptions::default().borderless(true).resizable(false).always_on_top(true)).centered().on_close(|s: &mut App, _| {
        s.quick.out = false;
        s.quick.edit.focused = false;
    }));
    tx.focus_when_shown("quick", false);
}

pub fn close(s: &mut App, tx: &mut Tx) {
    s.quick.edit.focused = false;
    if std::mem::take(&mut s.quick.here) {
        editor::take_back(s, tx);
    } else if s.quick.out {
        tx.close_window();
    }
}

fn save(s: &mut App, tx: &mut Tx) {
    let here = s.quick.here;
    let kept = s.keep_quick();
    close(s, tx);
    // The small window has a clock of its own, and nobody looks at the big one then.
    if kept && here {
        let words = match s.home() {
            None => "Saved to Inbox".into(),
            space => format!("Saved to Inbox in {}", s.space_name(space)),
        };
        s.say(words, None, tx);
    }
}

impl App {
    /// Makes a note of what was typed, in the Inbox, and opens nothing. The first line is its title.
    pub fn keep_quick(&mut self) -> bool {
        let words = std::mem::take(&mut self.quick.edit).text.trim().to_owned();
        if words.is_empty() {
            return false;
        }
        let (first, rest) = words.split_once('\n').unwrap_or((&words, ""));
        let mut blocks = vec![Data::new(Kind::Title, first.trim())];
        blocks.extend(clip::from_text(rest));
        if blocks.len() == 1 {
            blocks.push(Data::new(Kind::Text, ""));
        }
        let mut doc = Doc::new(blocks);
        let now = when::now();
        let head = Head { id: new_id(), title: doc.title().into(), preview: doc.preview(), created: now, edited: now, space: self.home(), ..Head::default() };
        self.saver.save(Save { head: head.clone(), changes: doc.take_changes() });
        self.notes.insert(0, head);
        self.relist();
        true
    }
}

fn body(s: &App, t: Theme) -> El {
    let to = match s.home() {
        space @ Some(_) => format!("Saves to Inbox in {}", s.space_name(space)),
        _ => "Saves to Inbox".into(),
    };
    let field = text_input(&s.quick.edit, theme::UI_FIND).key("quick").w_full().min_h(84.0).color(t.ink).caret(t.accent, t.selection)
        .placeholder("Quick note", t.soft).label("Quick note")
        .on_edit(|s: &mut App| &mut s.quick.edit)
        .return_inserts_newline(true).on_submit(save)
        .on_input_key(|s: &mut App, ev, tx| match ev.key {
            Key::Escape => {
                close(s, tx);
                true
            }
            _ => false,
        });
    let empty = s.quick.edit.text.trim().is_empty();
    col()
        .child(col().key("quick-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false })
            .child(el().w_full().px(20.0).py(18.0).child(field)))
        .child(ui::hair(t))
        .child(row().w_full().h(if t.phone { 60.0 } else { 50.0 }).pl(20.0).pr(9.0).gap(12.0).items_center()
            .child(text(to).font(theme::UI_SMALL).color(t.soft).grow(1.0).min_w(0.0).truncate())
            .child(ui::primary(t, "quick-save", "Save").opacity(if empty { 0.4 } else { 1.0 }).help("Save").help_keys(crate::keys::caps("mod+enter"))
                .on_press(save)))
}

pub fn view(s: &App, t: Theme, win: (f32, f32)) -> Option<El> {
    s.quick.here.then(|| {
        let wide = 620.0_f32.min(win.0 - if t.phone { 24.0 } else { 32.0 });
        let top = if t.phone { s.room.get().top + 8.0 } else { (win.1 * 0.11).floor() };
        let shade = Color::BLACK.alpha(if t.dark { 0.58 } else { 0.18 });
        let sheet = body(s, t).key("quick-box").instant_changes().w(wide).h(200.0).radius(16.0).fill(t.lift).border(1.0, if t.dark { t.line } else { t.hair })
            .shadow(14.0, 44.0, Color::BLACK.alpha(if t.dark { 0.6 } else { 0.18 })).role("dialog").label("Quick note").modal_tx(true, close);
        el().key("quick-shade").absolute(0.0, 0.0).w(win.0).h(win.1).fill(shade)
            .child(sheet.absolute(((win.0 - wide) / 2.0).floor(), top))
    })
}
