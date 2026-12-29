//! What every menu is made of: a white sheet, and rows with an icon.

use rune::{Color, El, Icon, Transition, col, el, icon, row, text};

use crate::theme::Theme;

/// The sheet menus and small windows lie on.
pub fn sheet(t: Theme) -> El {
    if t.phone {
        // It lies on the sheet that comes up from the bottom, see `phone::sheet`.
        return col().instant_changes().px(8.0);
    }
    float(t)
}

/// The same, where it stays beside what it is about on a phone too.
pub fn float(t: Theme) -> El {
    let (near, far) = if t.dark { (0.4, 0.6) } else { (0.06, 0.14) };
    // Rows are where they are drawn from the first frame, so a quick click never lands on another.
    col().instant_changes().px(5.0).py(5.0).radius(12.0).fill(t.lift).border(1.0, if t.dark { t.line } else { t.hair })
        .shadow(3.0, 10.0, Color::BLACK.alpha(near)).shadow(14.0, 36.0, Color::BLACK.alpha(far))
        .transition(Transition::none())
}

pub struct Row {
    el: El,
    label: El,
    left: El,
    end: Option<El>,
    t: Theme,
}

pub fn item(key: impl Into<String>, i: &'static Icon, name: impl Into<String>, t: Theme) -> Row {
    let name = name.into();
    Row {
        el: row().key(key.into()).w_full().h(if t.phone { 48.0 } else { 32.0 }).px(9.0).gap(if t.phone { 14.0 } else { 10.0 }).items_center().radius(8.0).hover_fill(t.chosen)
            .press_fill(t.line).focus_ring(2.0, -2.0, t.ink).role("menuitem").label(name.clone()),
        label: text(name).font(t.ui()).color(t.ink).grow(1.0).min_w(0.0).truncate(),
        left: icon(i, t.pic()).color(if t.phone { t.ink } else { t.soft }),
        end: None,
        t,
    }
}

impl Row {
    pub fn chosen(mut self, on: bool) -> Row {
        if on {
            self.el = self.el.fill(self.t.chosen);
        }
        self
    }

    /// Quiet words at the right, such as the keys that do the same.
    pub fn end(mut self, s: impl Into<String>) -> Row {
        let s = s.into();
        self.end = (!s.is_empty()).then(|| text(s).font(self.t.ui_small()).color(self.t.soft).truncate().shrink_by(0.0).max_w(140.0));
        self
    }

    /// Somebody's face instead of an icon.
    pub fn face(mut self, e: El) -> Row {
        self.left = e;
        self
    }

    pub fn tint(mut self, c: Option<Color>) -> Row {
        if let Some(c) = c {
            self.left = self.left.color(c);
        }
        self
    }

    pub fn el(self) -> El {
        self.el.child(self.left).child(self.label).children(self.end)
    }
}

pub fn line(t: Theme) -> El {
    el().w_full().px(9.0).py(5.0).child(el().w_full().h(1.0).fill(t.hair))
}
