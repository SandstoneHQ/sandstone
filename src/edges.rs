//! The edges of the sidebar and the list, which can be dragged to make them wider or narrower.

use rune::{Cursor, Drag, El, Phase, Tx, el};

use crate::app::App;
use crate::store::Write;
use crate::theme::{self, Theme};

/// The sidebar and the list: how wide they are, can be, and are at first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Widths {
    pub side: f32,
    pub list: f32,
}

const SIDE: (f32, f32) = (190.0, 340.0);
const LIST: (f32, f32) = (230.0, 460.0);
/// The page keeps this much.
const PAGE: f32 = 318.0;

impl Default for Widths {
    fn default() -> Widths {
        Widths { side: theme::SIDE_W, list: theme::LIST_W }
    }
}

impl Widths {
    pub fn read(s: &str) -> Widths {
        let mut n = s.split(' ').map(|x| x.parse::<f32>().ok().filter(|x| x.is_finite()));
        let usual = Widths::default();
        Widths { side: n.next().flatten().unwrap_or(usual.side), list: n.next().flatten().unwrap_or(usual.list) }.kept()
    }

    fn kept(self) -> Widths {
        Widths { side: self.side.clamp(SIDE.0, SIDE.1).round(), list: self.list.clamp(LIST.0, LIST.1).round() }
    }

    /// As wide as asked for where `room` allows it. The list gives way first, then the sidebar, and the page last.
    pub fn fit(self, room: f32, side: bool) -> Widths {
        let around = 18.0;
        if !side {
            return Widths { list: self.list.min((room - around - PAGE).max(LIST.0)), ..self };
        }
        let list = self.list.min((room - around - PAGE - self.side).max(LIST.0));
        Widths { side: self.side.min((room - around - PAGE - list).max(SIDE.0)), list }
    }
}

/// The edge at `x`. A double click gives back the usual width.
pub fn edge(s: &App, t: Theme, list: bool, x: f32, tall: f32) -> El {
    let key = if list { "edge-list" } else { "edge-side" };
    let held = s.pulling.is_some_and(|p| p.0 == list);
    let line = el().absolute(3.0, 14.0).w(2.0).h(tall - 44.0).radius(1.0).group_opacity(if held { 1.0 } else { 0.0 }, 1.0).fill(t.line);
    el().key(key).absolute(x - 4.0, 8.0).w(9.0).h(tall - 16.0).cursor(Cursor::ResizeColumn).hover_group().preserve_focus_on_press(true)
        .role("separator").label(if list { "Width of the list" } else { "Width of the sidebar" })
        .on_double_press(move |s: &mut App, _: &mut Tx| {
            let usual = Widths::default();
            if list { s.widths.list = usual.list } else { s.widths.side = usual.side }
            s.keep_widths();
        })
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
            match d.phase {
                Phase::Down => {
                    let now = s.shown_widths.get();
                    s.pulling = Some((list, if list { now.list } else { now.side }));
                }
                Phase::Move => {
                    let Some((_, from)) = s.pulling else { return tx.live_only() };
                    // A click that slips a little is no drag.
                    if d.dx.abs() < 2.0 && s.shown_widths.get() == s.widths {
                        return tx.live_only();
                    }
                    if list { s.widths.list = from + d.dx } else { s.widths.side = from + d.dx }
                    s.widths = s.widths.kept();
                }
                Phase::Up => {
                    s.pulling = None;
                    s.keep_widths();
                }
            }
        })
        .child(line)
}

impl App {
    fn keep_widths(&self) {
        self.saver.write(Write::Setting("widths", format!("{} {}", self.widths.side, self.widths.list)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_is_the_last_to_give_way() {
        let w = Widths { side: 340.0, list: 460.0 };
        assert_eq!(w.fit(1400.0, true), w);
        assert_eq!(w.fit(1000.0, true), Widths { side: 340.0, list: 324.0 });
        assert_eq!(w.fit(900.0, true), Widths { side: 334.0, list: 230.0 });
        assert_eq!(Widths::default().fit(640.0, false).list, 304.0, "as before in the smallest window");
        assert_eq!([Widths::read(""), Widths::read("x NaN")], [Widths::default(); 2]);
        assert_eq!(Widths::read("20 9000"), Widths { side: 190.0, list: 460.0 });
    }
}
