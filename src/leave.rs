//! A link in a dashboard or a plugin that leads to a service it doesn't get anything from. What is in the notes could
//! be written into such an address, so somebody sees all of it before the browser opens. Asked once for each service,
//! until Sandstone is closed.

use rune::{El, ScrollSpec, Tx, col, row, text};

use crate::app::App;
use crate::dash::board::host;
use crate::over::{self, Over};
use crate::theme::{self, Theme};
use crate::ui;

pub struct Leave {
    /// Which dashboard or plugin, and what it is called.
    of: String,
    name: String,
    url: String,
}

/// The same service: this name, or one of which it is a part. `github.com` belongs to `api.github.com`.
pub fn belongs(to: &str, from: &str) -> bool {
    let (to, from) = (to.to_ascii_lowercase(), from.to_ascii_lowercase());
    let part = |long: &str, short: &str| short.contains('.') && long.strip_suffix(short).is_some_and(|x| x.ends_with('.'));
    !to.is_empty() && (to == from || part(&to, &from) || part(&from, &to))
}

/// Opens a page, or shows where it leads first. `known` says that this is a place it gets things from anyway.
pub fn go(s: &mut App, of: &str, name: &str, url: &str, known: bool, tx: &mut Tx) {
    if !url.starts_with("https://") || url.chars().any(|c| c.is_control() || c.is_whitespace()) { return }
    if known || s.plugs.leaves.contains(&(of.to_owned(), host(url).to_ascii_lowercase())) { return crate::pieces::draw::open(s, url, tx) }
    if s.over.is_some() { return s.say("Links open once it is in the note", None, tx) }
    show(s, of, name, url, tx);
}

pub fn show(s: &mut App, of: &str, name: &str, url: &str, tx: &mut Tx) {
    over::open(s, Over::Leave(Box::new(Leave { of: of.to_owned(), name: name.to_owned(), url: url.to_owned() })), None, tx);
    tx.focus_when_shown("leave-open", true);
}

fn yes(s: &mut App, tx: &mut Tx) {
    let Some(Over::Leave(w)) = &s.over else { return };
    let (of, url) = (w.of.clone(), w.url.clone());
    s.plugs.leaves.insert((of, host(&url).to_ascii_lowercase()));
    over::close(s, tx);
    crate::pieces::draw::open(s, &url, tx);
}

pub fn view(_: &App, w: &Leave, t: Theme, win: (f32, f32)) -> El {
    let to = host(&w.url);
    let page = col().w_full().px(26.0).pt(26.0).pb(24.0)
        .child(text(format!("Open {to}?")).font(theme::UI_PAGE).color(t.ink).w_full().wrap().pr(30.0).pb(8.0))
        .child(text(format!("This link comes from {}. {to} sees everything that is in the address, so check whether anything of yours is in it.", w.name)).font(theme::UI).color(t.soft).w_full().wrap())
        .child(col().key("leave-url").w_full().max_h(180.0).mt(16.0).px(14.0).py(11.0).radius(9.0).fill(t.wash).scroll(ScrollSpec { stick_bottom: false })
            .child(text(w.url.clone()).font(theme::UI_SMALL.mono()).color(t.ink).w_full().wrap_anywhere().selectable(true)))
        .child(row().w_full().pt(20.0).gap(6.0).justify_end().child(ui::plain(t, "not-now", "Not now").h(36.0).on_press(over::close)).child(ui::primary(t, "leave-open", "Open it").h(36.0).on_press(yes)));
    ui::window_around(t, win, 460.0, "Open a page", page)
}

#[cfg(test)]
mod tests {
    use super::belongs;

    #[test]
    fn only_the_same_service_is_known() {
        for (a, b) in [("github.com", "api.github.com"), ("api.github.com", "github.com"), ("Example.com", "example.com")] { assert!(belongs(a, b), "{a} {b}") }
        for (a, b) in [("evil.com", "example.com"), ("notexample.com", "example.com"), ("evil.co.uk", "api.bank.co.uk"), ("com", "example.com"), ("", "")] { assert!(!belongs(a, b), "{a} {b}") }
    }
}
