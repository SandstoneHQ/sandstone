//! How many copies of Sandstone are in use. Once a day, at most, a copy that we gave out says which version it is, on
//! which system, and whether this is its first time ever, this week and this month. That is all, docs/counting.md has
//! every word of it. Nothing goes out before somebody saw the notice, and nothing at all once it is turned off.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use rune::{El, Tx, Waker, col, el, icon, row, text};

use crate::app::App;
use crate::over::{self, Over};
use crate::phone::Stop;
use crate::store::{Hand, Store, Write};
use crate::theme::{self, Theme};
use crate::{icons, popup, ui, when};

/// What somebody answered, and what this device remembers to know a first time from a second. Two, so that whoever sends
/// never writes over an answer.
const SAID: &str = "count";
const KEPT: &str = "counted";

/// Seconds that the notice is on the screen before it was seen, from the start to the first count, and between two tries.
const SEEN: f64 = 10.0;
const CALM: f64 = 5.0;
const AGAIN: i64 = 1_800;
/// Tries in a day.
const TRIES: u32 = 4;
const DAY: i64 = 86_400;

pub const SYSTEM: &str = if cfg!(target_os = "macos") { "macos" } else if cfg!(target_os = "android") { "android" } else if cfg!(windows) { "windows" } else { "linux" };
/// The same, as people write it.
pub const SYSTEM_NAME: &str = if cfg!(target_os = "macos") { "macOS" } else if cfg!(target_os = "android") { "Android" } else if cfg!(windows) { "Windows" } else { "Linux" };

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Said {
    /// Nobody saw the notice yet.
    #[default]
    Nothing,
    /// It was on the screen for a while. That counts from the next start.
    Seen,
    Yes,
    No,
}

impl Said {
    fn read(s: &str) -> Said {
        match s { "seen" => Said::Seen, "yes" => Said::Yes, "no" => Said::No, _ => Said::Nothing }
    }

    fn word(self) -> &'static str {
        match self { Said::Nothing => "", Said::Seen => "seen", Said::Yes => "yes", Said::No => "no" }
    }
}

/// What has to be remembered. Days are since 1970, in UTC.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    /// The day of the last count.
    last: Option<i64>,
    /// A day, how often it was tried then, and when the last time was.
    tried: (i64, u32, i64),
    /// The last message, as it went out.
    pub sent: String,
}

impl Kept {
    fn read(s: &str) -> Kept {
        let mut k = Kept::default();
        for l in s.lines() {
            match l.split_once(' ') {
                Some(("last", d)) => k.last = d.parse().ok(),
                Some(("tried", x)) => {
                    let mut x = x.split(' ').map(|n| n.parse::<i64>().unwrap_or(0));
                    let mut n = || x.next().unwrap_or(0);
                    k.tried = (n(), n().clamp(0, 99) as u32, n());
                }
                Some(("sent", x)) => k.sent = x.into(),
                _ => {}
            }
        }
        k
    }

    fn write(&self) -> String {
        let mut out = self.last.map_or(String::new(), |d| format!("last {d}\n"));
        if self.tried.1 > 0 { out.push_str(&format!("tried {} {} {}\n", self.tried.0, self.tried.1, self.tried.2)) }
        if !self.sent.is_empty() { out.push_str(&format!("sent {}\n", self.sent)) }
        out
    }

    /// Nothing was counted today, and it wasn't tried just now or too often.
    fn due(&self, now: i64) -> bool {
        let day = now.div_euclid(DAY);
        self.last.is_none_or(|l| l < day) && (self.tried.0 != day || self.tried.1 < TRIES && !(0..AGAIN).contains(&(now - self.tried.2)))
    }

    /// The clock was ahead when it counted last. From tomorrow it goes on as before.
    fn mend(&mut self, now: i64) -> bool {
        let day = now.div_euclid(DAY);
        let ahead = self.last.is_some_and(|l| l > day);
        if ahead { self.last = Some(day) }
        ahead
    }

    /// All that is ever said.
    pub fn message(&self, now: i64) -> String {
        let day = now.div_euclid(DAY);
        // 1 January 1970 was a Thursday, and weeks begin on Monday.
        let week = |d: i64| (d + 3).div_euclid(7);
        let month = |d: i64| { let (y, m, _) = when::date(d); (y, m) };
        let (new, week, month) = (self.last.is_none(), self.last.is_none_or(|l| week(l) != week(day)), self.last.is_none_or(|l| month(l) != month(day)));
        format!(r#"{{"version":"{}","system":"{SYSTEM}","new":{new},"week":{week},"month":{month}}}"#, crate::update::VERSION)
    }
}

#[derive(Default)]
pub struct Count {
    /// Where it goes. None on a copy that isn't counted.
    place: Option<String>,
    /// `DO_NOT_TRACK` is set on this computer.
    barred: bool,
    pub said: Said,
    pub kept: Kept,
    /// Somebody knew of it before this start, or said yes since.
    may: bool,
    /// The day this window was opened, which is a day of use even when it is never in front.
    opened: i64,
    /// Since when the notice is on the screen.
    since: Option<f64>,
    look_at: Option<f64>,
    flying: Option<Receiver<Kept>>,
    waker: Option<Waker>,
    /// Seconds between the clock and now, for tests.
    pub away: i64,
}

impl Count {
    /// Nothing is ever sent from pictures.
    pub(crate) fn never(&mut self) {
        self.look_at = Some(f64::MAX);
    }
}

/// One that was sent, for pictures.
pub(crate) fn sample() -> Kept {
    Kept { last: Some(20_815), sent: format!(r#"{{"version":"{}","system":"{SYSTEM}","new":false,"week":true,"month":false}}"#, crate::update::VERSION), ..Kept::default() }
}

fn now(s: &App) -> i64 {
    when::now() + s.count.away
}

/// As it was kept on this device.
pub fn read(said: Option<String>, kept: Option<String>) -> Count {
    let said = Said::read(&said.unwrap_or_default());
    Count { said, kept: Kept::read(&kept.unwrap_or_default()), may: matches!(said, Said::Seen | Said::Yes), ..Count::default() }
}

/// Only a copy that we gave out has an address in it, which bin/pack puts there. `SANDSTONE_COUNT` is for tests.
pub fn start(s: &mut App, w: Waker) {
    s.count.waker = Some(w);
    if s.installed {
        let to = std::env::var("SANDSTONE_COUNT").ok().or_else(|| option_env!("SANDSTONE_COUNT").map(str::to_owned));
        begin(s, to.filter(|x| !x.is_empty()), std::env::var("DO_NOT_TRACK").is_ok_and(|x| !matches!(x.trim(), "" | "0" | "false")));
    }
}

pub fn begin(s: &mut App, place: Option<String>, barred: bool) {
    let day = now(s).div_euclid(DAY);
    let c = &mut s.count;
    (c.place, c.barred, c.opened, c.look_at) = (place, barred, day, None);
}

/// Nothing is on its way.
pub fn quiet(s: &App) -> bool {
    s.count.flying.is_none()
}

/// It wants to tell somebody.
fn asks(s: &App) -> bool {
    s.count.place.is_some() && !s.count.barred && matches!(s.count.said, Said::Nothing | Said::Seen) && !s.first()
}

/// The notice can be seen now.
fn on_screen(s: &App) -> bool {
    asks(s) && s.focused.get() && s.over.is_none() && s.find.is_none() && s.web.is_none() && s.menu.is_none()
        && if s.phone.get() { s.trail.here() == Stop::Home } else { s.side_shown.get() || s.hide < 2 && s.with_list() }
}

fn say(s: &mut App, x: Said) {
    s.count.said = x;
    s.saver.write(Write::Setting(SAID, x.word().into()));
}

/// Another window may have an answer by now, which this doesn't touch.
fn seen(s: &mut App) {
    s.count.said = Said::Seen;
    let hand = s.saver.hand();
    std::thread::spawn(move || hand.with(|x| alone(x, |x| {
        if x.setting(SAID)?.unwrap_or_default().is_empty() { x.put_setting(SAID, Said::Seen.word()) } else { Ok(()) }
    })));
}

/// Nobody else writes to these notes between what `f` reads and what it writes, not even another window.
pub(crate) fn alone<R>(x: &mut dyn Store, f: impl FnOnce(&mut dyn Store) -> Result<R, String>) -> Result<R, String> {
    let mut tell = |w: &str| x.sync().is_some_and(|(db, _)| db.execute_batch(w).is_ok());
    let locked = tell("BEGIN IMMEDIATE");
    let done = f(x);
    if locked { x.sync().map_or(Ok(()), |(db, _)| db.execute_batch("COMMIT")).map_err(|e| e.to_string())? }
    done
}

pub fn yes(s: &mut App, tx: &mut Tx) {
    if s.count.said == Said::No {
        // What was known went when it was turned off. So that nobody counts twice, today is over and this copy isn't new.
        s.count.kept = Kept { last: Some(now(s).div_euclid(DAY)), ..Kept::default() };
        s.saver.write(Write::Setting(KEPT, s.count.kept.write()));
    }
    say(s, Said::Yes);
    (s.count.may, s.count.look_at) = (true, Some(tx.clock()));
}

/// Nothing goes out from here on, not even that. What was kept for it goes.
pub fn no(s: &mut App) {
    say(s, Said::No);
    s.saver.write(Write::Setting(KEPT, String::new()));
    (s.count.may, s.count.kept, s.count.flying) = (false, Kept::default(), None);
}

/// Called with everything else that waits. Returns whether something on screen changed.
pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    if s.count.place.is_none() || s.count.barred { return false }
    let mut shown = false;
    match s.count.flying.as_ref().map(Receiver::try_recv) {
        Some(Ok(k)) => {
            (s.count.flying, s.count.kept) = (None, k);
            shown = matches!(s.over, Some(Over::Count));
        }
        Some(Err(TryRecvError::Disconnected)) => s.count.flying = None,
        _ => {}
    }
    if s.count.said == Said::Nothing {
        if on_screen(s) {
            let since = *s.count.since.get_or_insert(clock);
            if clock + 1e-4 >= since + SEEN { seen(s) } else { tx.wake_at(since + SEEN) }
        } else {
            s.count.since = None;
        }
    }
    let at = *s.count.look_at.get_or_insert(clock + CALM);
    if clock + 1e-4 < at {
        // Only the first look wakes the app. After that it looks when somebody does something anyway.
        if at <= clock + CALM { tx.wake_at(at) }
        return shown;
    }
    s.count.look_at = Some(clock + 60.0);
    let now = now(s);
    if !s.count.may || s.count.flying.is_some() || !(s.focused.get() || s.count.opened == now.div_euclid(DAY)) { return shown }
    if s.count.kept.mend(now) { s.saver.write(Write::Setting(KEPT, s.count.kept.write())) }
    if s.count.kept.due(now) { send(s, now) }
    shown
}

/// On a thread of its own, so that nothing ever waits for it. Another window on the same notes may have been faster, so
/// what is on the disk decides.
fn send(s: &mut App, now: i64) {
    let Some(place) = s.count.place.clone() else { return };
    let (hand, waker, (tell, told)) = (s.saver.hand(), s.count.waker.clone(), channel());
    s.count.flying = Some(told);
    std::thread::spawn(move || {
        let done = once(&hand, &place, now);
        if let Some(k) = done { let _ = tell.send(k); }
        // Without an answer the other end hears that nobody is here any more.
        drop(tell);
        if let Some(w) = waker { w() }
    });
}

fn once(hand: &Hand, place: &str, now: i64) -> Option<Kept> {
    let day = now.div_euclid(DAY);
    let (k, go) = hand.with(move |x| alone(x, |x| {
        let mut k = Kept::read(&x.setting(KEPT)?.unwrap_or_default());
        let go = Said::read(&x.setting(SAID)?.unwrap_or_default()) != Said::No && k.due(now);
        if go {
            k.tried = (day, if k.tried.0 == day { k.tried.1 + 1 } else { 1 }, now);
            x.put_setting(KEPT, &k.write())?;
        }
        Ok((k, go))
    })).ok()?;
    if !go { return Some(k) }
    let words = k.message(now);
    if !post(place, &words) { return Some(k) }
    hand.with(move |x| alone(x, |x| {
        let mut k = Kept::read(&x.setting(KEPT)?.unwrap_or_default());
        if Said::read(&x.setting(SAID)?.unwrap_or_default()) == Said::No { return Ok(Kept::default()) }
        (k.last, k.tried, k.sent) = (Some(day), (0, 0, 0), words);
        x.put_setting(KEPT, &k.write())?;
        Ok(k)
    })).ok()
}

/// 204 is the only answer that counts. It follows nothing, keeps no cookies and names only the program.
fn post(place: &str, words: &str) -> bool {
    let agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(20))).user_agent("Sandstone").max_redirects(0).build().new_agent();
    agent.post(place).header("Content-Type", "application/json").send(words).is_ok_and(|r| r.status().as_u16() == 204)
}

// What people see.

pub fn open(s: &mut App, tx: &mut Tx) {
    over::open(s, Over::Count, None, tx);
}

/// At the bottom of the sidebar, or of the list in a window without one. On a phone it is in the library.
pub fn notice(s: &App, t: Theme) -> Option<El> {
    if !asks(s) { return None }
    let words = format!("Once a day, Sandstone sends us its version, your system ({SYSTEM_NAME}), and if it\u{2019}s the first time this week, this month or ever. It never sends your notes or who you are.");
    let small = |e: El| if t.phone { e } else { e.h(28.0).px(10.0) };
    let b = col().key("count").w_full().px(if t.phone { 16.0 } else { 12.0 }).pt(12.0).pb(10.0).gap(4.0).radius(12.0).fill(t.lift).border(1.0, t.line).role("group").label("We count installs")
        .child(text("We count installs").font(theme::UI_ON).color(t.ink))
        .child(ui::small(t, words).w_full().wrap())
        .child(row().key("count-see").h(t.tall(24.0)).gap(3.0).items_center().radius(6.0).role("button").label("See what is sent").focusable(true).focus_ring(2.0, 1.0, t.ink).on_press(open)
            .child(text("See what is sent").font(theme::UI_LABEL).color(t.ink)).child(icon(&icons::CHEV, 13.0).color(t.soft)))
        .child(row().w_full().pt(4.0).gap(6.0)
            .child(small(ui::outline(t, "count-yes", "OK")).grow(1.0).on_press(yes))
            .child(small(ui::outline(t, "count-no", "Turn off")).grow(1.0).on_press(|s: &mut App, tx: &mut Tx| {
                no(s);
                s.say("Counting is off. Nothing is sent", None, tx);
            })));
    Some(el().w_full().px(if t.phone { 0.0 } else { 10.0 }).pt(if t.phone { 16.0 } else { 6.0 }).pb(if t.phone { 0.0 } else { 2.0 }).child(b))
}

/// The way here from the menu about what is saved.
pub fn way(t: Theme) -> El {
    ui::plain(t, "m-count", "What we count").w_full().on_press(|s: &mut App, tx: &mut Tx| {
        popup::close(s, tx);
        open(s, tx);
    })
}

pub fn view(s: &App, t: Theme, win: (f32, f32)) -> El {
    let c = &s.count;
    let on = c.said != Said::No;
    let said = |x: &str| text(x.to_owned()).font(theme::UI).color(t.soft).w_full().wrap();
    let page = col().w_full().px(26.0).pt(26.0).pb(26.0).gap(14.0)
        .child(text("What we count").font(theme::UI_PAGE).color(t.ink).w_full().wrap().pr(30.0))
        .child(said("We want to know how many people use Sandstone, and on which systems. On days you use it, it sends us this one short message. Your name isn\u{2019}t in it, and neither is an ID or anything from your notes."));
    let page = if c.place.is_none() {
        page.child(said("This copy was built from the code, so it is never counted."))
    } else if c.barred {
        page.child(said("DO_NOT_TRACK is set on this computer, so nothing is sent."))
    } else {
        let sw = row().key("count-on").w_full().h(t.tall(36.0)).items_center().role("switch").label("Count this copy").checked(on).cursor(rune::Cursor::Pointer).focusable(true).focus_ring(2.0, 3.0, t.ink).radius(8.0)
            .on_press(|s: &mut App, tx: &mut Tx| if s.count.said == Said::No { yes(s, tx) } else { no(s) })
            .child(text("Count this copy").font(theme::UI_ON).color(t.ink).grow(1.0)).child(ui::knob(t, on));
        let page = page.child(sw);
        if !on {
            page.child(said("Nothing is sent. What this device kept for it is deleted."))
        } else {
            let (when, words) = match c.kept.last.filter(|_| !c.kept.sent.is_empty()) {
                Some(day) => { let (_, m, d) = when::date(day); (format!("Sent on {d} {}", when::month_name(m)), c.kept.sent.clone()) }
                None if c.kept.last.is_some() => ("Nothing was sent yet. The next one goes out tomorrow at the earliest and looks like this".to_owned(), c.kept.message((now(s).div_euclid(DAY) + 1) * DAY)),
                None => ("Nothing was sent yet. The first one looks like this".to_owned(), c.kept.message(now(s))),
            };
            page.child(col().w_full().gap(8.0).child(ui::small(t, when).w_full().wrap())
                .child(el().w_full().px(14.0).py(11.0).radius(9.0).fill(t.wash).child(text(words).key("count-sent").font(theme::UI_CODE).color(t.ink).w_full().wrap_anywhere().selectable(true)))
                .child(ui::small(t, "\u{201c}new\u{201d} is true the very first time. \u{201c}week\u{201d} and \u{201c}month\u{201d} are true the first time in each.").w_full().wrap()))
        }
    };
    ui::window_around(t, win, 460.0, "What we count", page)
}
