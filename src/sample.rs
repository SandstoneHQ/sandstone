//! Made-up notes, for pictures, tests and measuring.

use crate::dash::{feed, gallery, mcp::Tool, web::Stop, window::{Kind as Kind2, Win}};
use rune::{Mark, MarkRange, TextEdit, Tx};

use crate::plan::{Every, Plan};
use crate::plug;
use crate::sync::book::Own;
use crate::agents::Spot;
use crate::shortcuts::Tab;
use crate::agents::Tab as Tab2;
use crate::app::App;
use crate::apps::{Drop, Id, Page};
use crate::apps::calendar::connect::{Connect, From, Side};
use crate::apps::calendar::outside;

use crate::doc::{Changes, Data, Doc, Kind, Pos, Sel};
use crate::library::Scope;
use crate::looks::{Part, Pick};
use crate::bring::view::Bring;
use crate::over::Over;
use crate::pictures::{Pic, Width};
use crate::popup::{At, Menu};
use crate::prefs::Mode;
use crate::theme::{Face, Size};
use crate::account::{Account, Device, Step};
use crate::share::{Sent, Share, What};
use crate::sync::line::{Now, Trouble};
use crate::sync::wire::{Invite, Let, Level, Me, Person, Role, Space};
use crate::store::{Folder, Head, Save, Sqlite, Store, Write};
use crate::when::{self, Date};

fn todo(done: bool, s: &str) -> Data {
    Data::new(Kind::Todo { level: 0, done, plan: Plan::NONE }, s)
}

/// Marks the first `part` of `d`.
fn mark(mut d: Data, part: &str, m: Mark) -> Data {
    let at = d.text.find(part).expect("the words to mark");
    d.marks.push(MarkRange::new(at..at + part.len(), m));
    d
}

pub fn brief() -> Vec<Data> {
    let p = |s: &str| Data::new(Kind::Text, s);
    let h = |s: &str| Data::new(Kind::Heading, s);
    vec![
        Data::new(Kind::Title, "Design brief"),
        mark(mark(p("64 flats in the old office tower, shops at street level. Planning will only accept it if the bronze screen stays. Budget is fixed, so if we run over, the roof terrace goes first."),
            "the bronze screen stays", Mark::Bold), "the roof terrace", Mark::Italic),
        h("From Monday\u{2019}s meeting"),
        todo(true, "Keep the original stair"),
        todo(true, "Plant room moves to the roof"),
        todo(false, "Confirm the window supplier"),
        todo(false, "Get the facade sample to the city"),
        h("Parking"),
        mark(p("Client wants 40 spaces, the city wants 15. Pavle is asking the traffic consultant for a number we can defend."),
            "traffic consultant", Mark::Link("https://example.com/traffic".into())),
        Data::new(Kind::Quote, "Can you make it look less like a building?"),
        Data::new(Kind::Subheading, "Order of work"),
        Data::new(Kind::Number(0), "Facade and ground floor"),
        Data::new(Kind::Number(0), "Stairs, then the plant room"),
        Data::new(Kind::Bullet(1), "Ask for full-size pieces"),
        Data::new(Kind::Number(0), "Everything else"),
        Data::new(Kind::Rule, ""),
        mark(p("Flat sizes come from sizes.csv, the one from 12 November."), "sizes.csv", Mark::Code),
        Data::new(Kind::Code, "north  54 m2  12 flats\nsouth  71 m2  20 flats"),
        Data::new(Kind::Bullet(0), "Ignore the older one"),
        Data::new(Kind::Bullet(0), "Balconies are not counted"),
    ]
}

pub fn others() -> Vec<Vec<Data>> {
    let p = |s: &str| Data::new(Kind::Text, s);
    vec![
        vec![Data::new(Kind::Title, "Weekly review"), p("Submission is the last Friday in January. Facade and ground floor first, the rest can wait."),
            todo(true, "Survey sent to the engineer"), todo(false, "Price both window options")],
        vec![Data::new(Kind::Title, "Talk at the school"), p("25 minutes plus questions, about 60 second-year students. Show the mistakes. They see enough finished buildings.")],
        vec![Data::new(Kind::Title, "Stockholm, three days"), p("Train at 6:40, back on the late flight Tuesday. Pavle has the tickets.")],
        vec![Data::new(Kind::Title, "Coffee machine settings"), p("New beans, so the old numbers are useless. Too sour at 24 s.")],
        vec![Data::new(Kind::Title, "Library books"), p("Two can be renewed online.")],
    ]
}

/// A made-up note of at least `words` words, the same every time: headings, paragraphs of 25 to
/// 85 words, lists, checklists, quotes and code, with some bold words and links.
pub fn long(words: usize) -> Vec<Data> {
    const W: &[&str] = &["amber", "lantern", "orchard", "quiet", "harbor", "copper", "meadow", "signal", "drift", "pebble",
        "willow", "ember", "tide", "cinder", "fable", "glacier", "hollow", "juniper", "kestrel", "lumen", "marrow", "nimbus",
        "opal", "prism", "quill", "ripple", "sable", "thistle", "umber", "vellum", "wander", "yarrow", "zephyr", "bramble",
        "cobalt", "dune", "fern", "grove", "heron", "isle", "the", "a", "of", "and", "to", "in", "with", "under", "over", "before"];
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut rnd = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut out = vec![Data::new(Kind::Title, "A very long note")];
    let mut count = 0;
    let mut say = |kind: Kind, n: usize, rnd: &mut dyn FnMut(usize) -> usize| {
        count += n;
        let s: Vec<&str> = (0..n).map(|_| W[rnd(W.len())]).collect();
        out.push(Data::new(kind, s.join(" ")));
        if kind == Kind::Text && rnd(3) == 0 {
            let d = out.last_mut().unwrap();
            let bold = s[0].len() + 1 + s[1].len();
            d.marks.push(MarkRange::new(0..bold, Mark::Bold));
            let last = s[n - 1].len();
            d.marks.push(MarkRange::new(d.text.len() - last..d.text.len(), Mark::Link("https://example.com/".into())));
        }
        count
    };
    loop {
        say(Kind::Heading, 4, &mut rnd);
        for sub in 0..3 {
            say(Kind::Subheading, 3, &mut rnd);
            for _ in 0..2 {
                let n = 25 + rnd(60);
                say(Kind::Text, n, &mut rnd);
            }
            for _ in 0..4 + rnd(5) {
                let n = 4 + rnd(10);
                let kind = [Kind::Bullet(0), Kind::Number(0), Kind::Todo { level: 0, done: n % 2 == 0, plan: Plan::NONE }][sub];
                say(kind, n, &mut rnd);
            }
            let n = 12 + rnd(20);
            if say(if sub == 0 { Kind::Quote } else { Kind::Code }, n, &mut rnd) >= words {
                return out;
            }
        }
    }
}

thread_local! {
    /// Names as long as people really make them, everywhere: for the sweep, and for pictures with `SANDSTONE_LONG=1`.
    pub static LONG: std::cell::Cell<bool> = std::cell::Cell::new(std::env::var_os("SANDSTONE_LONG").is_some());
}

/// `name`, or a very long one that begins with it and has a word that fits nowhere.
fn named(name: &str) -> String {
    if LONG.get() { format!("{name} with everything we agreed on last spring, Donaudampfschifffahrtsgesellschaftskapit\u{e4}n and others") } else { name.into() }
}

fn tagged(name: &str) -> String {
    if LONG.get() { format!("{name}-with-everything-we-agreed-on-last-spring-and-the-summer-after") } else { name.into() }
}

/// Fills a store with `notes`, the first one the newest.
pub fn fill(store: &mut dyn Store, notes: Vec<Vec<Data>>) {
    for (i, blocks) in notes.into_iter().enumerate() {
        let mut blocks = blocks;
        if let Some(t) = blocks.first_mut().filter(|_| LONG.get()) { t.text = named(&t.text) }
        let mut doc = Doc::new(blocks);
        // Counted from midnight, so what is from today is from today at every hour.
        let now = when::now();
        let midnight = now - (now + crate::store::local_offset()).rem_euclid(86_400);
        let at = [now, (now - 5400).max(midnight), midnight - 32_000, midnight - 200_000, midnight - 850_000, midnight - 3_000_000][i.min(5)];
        let head = Head { id: i as u64 + 1, title: doc.title().into(), preview: doc.preview(), created: at, edited: at, ..Head::default() };
        store.save(&Save { head, changes: doc.take_changes() }).expect("a store that takes notes");
    }
}

/// Some folders, with the sample notes in them.
fn folders(store: &mut Sqlite) {
    let f = |id, name: &str, parent, color: Option<&str>| Folder { id, name: named(name), space: None, parent, pos: id as f64, color: color.map(Into::into), columns: None, section: false, project: None, due: None, templates: false };
    for f in [f(1, "Studio", None, None), f(2, "Harbour Tower", Some(1), Some("#3b74d1")), f(3, "Canal Houses", Some(1), None),
        f(4, "Home", None, None), f(5, "Travel", Some(4), None), f(6, "Recipes", Some(4), None), f(7, "Writing", None, Some("#c96a16"))] {
        store.put_folder(&f).expect("a store that takes folders");
    }
    store.put_setting("unfolded", "1").expect("a store that takes settings");
    for mut head in store.list().expect("the notes just written") {
        (head.tags, head.date, head.status) = match head.id {
            1 => (vec![tagged("brief")], None, None),
            2 => (vec![tagged("planning")], Some(Date { day: when::today(crate::store::local_offset()) + 2, minute: Some(600) }), Some("doing".into())),
            3 => (vec![tagged("talk"), tagged("reading")], Some(Date { day: when::today(crate::store::local_offset()) + 6, minute: None }), None),
            4 => (vec![tagged("trip")], None, None),
            _ => Default::default(),
        };
        (head.folder, head.pinned) = match head.id {
            1 => (Some(2), true),
            2 => (Some(2), false),
            3 => (Some(7), false),
            4 => (Some(5), false),
            _ => (None, false),
        };
        store.save(&Save { head, changes: Changes::default() }).expect("a store that takes notes");
    }
}

/// Events of every kind: with an end, over days, and those that come back.
fn events(s: &mut App) {
    use crate::times::{Remind, Times};
    let today = when::today(s.offset);
    let monday = today - when::weekday(today) as i64;
    let every = |w: &str, d: i64| crate::plan::read_every(w, d as i32);
    let all = [
        ("Stand-up", Some(2), monday - 14, Some(555), Times { long: 15, every: every("every day", monday), ..Times::default() }),
        ("Site meeting", Some(2), monday - 13, Some(600), Times { long: 90, every: every("every week", monday - 13), skip: vec![(monday + 8) as i32], remind: Remind::Before(60), ..Times::default() }),
        ("Ferry to the island", Some(5), monday + 4, None, Times { long: 4 * 1440, ..Times::default() }),
        ("Exhibition at the town hall", Some(3), monday + 8, None, Times { long: 2 * 1440, ..Times::default() }),
        ("Pay the studio rent", None, today + 1, None, Times { every: every("every month", today + 1), ..Times::default() }),
        ("Night train to Vienna", Some(5), monday + 16, Some(1290), Times { long: 600, ..Times::default() }),
    ];
    for (i, (title, folder, day, minute, times)) in all.into_iter().enumerate() {
        let title = named(title);
        let mut head = Head { id: 1200 + i as u64, title: title.clone(), created: when::now(), edited: when::now() - i as i64 * 900, folder, date: Some(when::Date { day, minute }), times, ..Head::default() };
        head.preview = "Bring the drawings and the keys.".into();
        s.notes.insert(0, head.clone());
        let words = vec![(Data::new(Kind::Title, &title), 0.0), (Data::new(Kind::Text, "Bring the drawings and the keys."), 1.0)];
        s.saver.save(crate::store::Save { head, changes: crate::doc::Changes { written: words, removed: Vec::new() } });
    }
    s.saver.settle(std::time::Duration::from_secs(5));
    s.relist();
}

fn event_open(s: &mut App, id: u64, day: Option<i64>) {
    page(s, Page::One(Id::Calendar));
    events(s);
    crate::event::look(s, id, day, &mut Tx::default());
}

/// A full day, with something late, something others wrote and something for tomorrow.
fn a_day(s: &mut App) {
    together(s);
    plans(s, true);
    let today = when::today(s.offset);
    let mut put = |id: u64, name: &str, folder: Option<u64>, day: i64, hour: Option<u16>, long: u32| {
        s.notes.push(Head { id, title: name.into(), folder, created: 1, edited: 1, date: Some(when::Date { day: today + day, minute: hour }), times: crate::times::Times { long, ..Default::default() }, ..Head::default() });
    };
    let at = |h: u16, m: u16| Some(h * 60 + m);
    put(1401, "Milan, the furniture fair", Some(3), -1, None, 3 * 1440);
    put(1402, "Standup", Some(3), 0, at(8, 45), 15);
    put(1403, "Planning committee", Some(3), 0, at(10, 0), 150);
    put(1404, "Lunch with Ana", None, 0, at(13, 0), 60);
    put(1405, "Train to Milan", None, 0, at(21, 15), 195);
    put(1406, "Dentist", None, 1, at(8, 30), 45);
    let now = when::now();
    let task = |words: &str, day: i64, minute: Option<u16>| Data::new(Kind::Todo { level: 0, done: false, plan: Plan { day: i32::try_from(today + day).ok(), minute, ..Plan::NONE } }, words);
    let all = vec![Data::new(Kind::Title, "Around the house"), task("Call the bank about the card", 0, at(16, 30)), task("Water the plants", 0, None), task("Pay for the parking", 0, None), task("Pack the grey suitcase", 1, None)];
    let head = Head { id: 1407, title: "Around the house".into(), created: now, edited: now, ..Head::default() };
    s.notes.push(head.clone());
    s.saver.save(crate::store::Save { head, changes: crate::doc::Changes { written: all.into_iter().enumerate().map(|(i, d)| (d, i as f64)).collect(), removed: Vec::new() } });
    s.saver.settle(std::time::Duration::from_secs(5));
    // What others did since the last look.
    s.news = Default::default();
    crate::news::told(s, &[(0, now - 100_000)], true);
}

/// A full week, with things at the same time, one that goes on past midnight, tasks with an hour and without a day, and a trip.
fn a_week(s: &mut App) {
    plans(s, false);
    let today = when::today(s.offset);
    let first = today - when::weekday(today) as i64;
    let mut put = |id: u64, name: &str, folder: Option<u64>, day: i64, hour: Option<u16>, long: u32, every: Option<crate::plan::Every>| {
        let times = crate::times::Times { long, every, ..Default::default() };
        s.notes.push(Head { id, title: name.into(), folder, created: 1, edited: 1, date: Some(when::Date { day: first + day, minute: hour }), times, ..Head::default() });
    };
    let at = |h: u16, m: u16| Some(h * 60 + m);
    put(1301, "Standup", Some(3), 0, at(9, 0), 15, Some(crate::plan::Every::Weeks(1, 0b11111)));
    put(1302, "Site visit with the engineer", Some(3), 0, at(10, 0), 120, None);
    put(1303, "Call the glass supplier", Some(4), 0, at(11, 0), 30, None);
    put(1304, "Lunch with Ana", None, 1, at(13, 0), 60, None);
    put(1305, "Design review", Some(3), 1, at(14, 0), 90, None);
    put(1306, "Interview, Nikola", Some(4), 1, at(14, 30), 60, None);
    put(1307, "Budget", Some(3), 1, at(15, 0), 60, None);
    put(1308, "Dentist", None, 2, at(8, 30), 45, None);
    put(1309, "Board game night", None, 4, at(21, 0), 240, None);
    put(1310, "Milan, the furniture fair", Some(4), 3, None, 2 * 1440, None);
    put(1311, "Planning committee", Some(3), 3, at(10, 0), 150, None);
    put(1312, "Train to Milan", None, 3, at(16, 15), 195, None);
    put(1313, "Submission is due", Some(3), 4, None, 0, None);
    s.relist();
    s.visit(Page::One(Id::Calendar), &mut Tx::default());
    plug::tell(s, "calendar.sandstone", None, "press", &[("what", "week")], 0.0);
}

/// The notes of an office at work, for the boards, the calendar and the lists: a title, folder, status, day from today,
/// hour, line and checkboxes.
type Work = (&'static str, Option<u64>, Option<&'static str>, Option<(i64, Option<i64>)>, &'static str, &'static [(bool, &'static str)]);

const WORK: &[Work] = &[
    ("Facade sample", Some(2), Some("doing"), Some((2, Some(600))), "Two bronze finishes, brushed and patinated. Look at both outside, the light in the office lies.", &[]),
    ("Window supplier", Some(2), Some("doing"), None, "Three quotes. The cheapest can\u{2019}t do the 45 mm frame, so it is between the other two.", &[(false, "Ask for the frame drawing"), (true, "Call the one in Graz")]),
    ("Planning drawings", Some(2), Some("doing"), Some((6, None)), "Plans and sections done. Elevations wait for the facade.", &[]),
    ("Ground floor tenants", Some(2), Some("review"), Some((3, Some(870))), "Bakery and a bookshop. The bakery needs an extract duct, which nobody has drawn.", &[]),
    ("Fire strategy", Some(2), Some("review"), None, "Engineer accepts the old stair if we replace the lobby doors.", &[]),
    ("Stair handrail", Some(2), Some("ideas"), None, "The brass is original. Two repair quotes, both high.", &[]),
    ("Lobby lighting", Some(2), Some("ideas"), None, "No ceiling spots, the client hated them last time.", &[]),
    ("Roof plant room", Some(2), Some("done"), None, "Moved up from the basement. Bikes go downstairs.", &[]),
    ("Structural survey", Some(2), Some("done"), Some((-9, Some(540))), "Frame is fine. Two columns need repair below ground.", &[]),
    ("Measure no. 14", Some(3), Some("c1"), Some((5, Some(510))), "Tenant is home until noon. Bring the laser.", &[(false, "Charge the laser"), (false, "Ask about the back door")]),
    ("Attic at no. 9", Some(3), Some("c1"), None, "Hatch is painted shut. Ask Ines who has the ladder.", &[]),
    ("Roof at no. 12", Some(3), Some("c2"), None, "Tiles can be reused, about a third are broken. Gutter has to move 10 cm.", &[]),
    ("Party wall letter", Some(3), Some("c2"), Some((3, None)), "Neighbour at no. 16 wants it in writing before we touch the chimney.", &[]),
    ("Kitchens", Some(3), Some("c3"), Some((-4, Some(660))), "Ines prefers the one along the back wall. Costs a window seat.", &[(true, "Send both drawings"), (false, "Price the longer worktop")]),
    ("Brick cleaning test", Some(3), Some("c4"), Some((-14, None)), "Water only. The chemical one took the face off the brick.", &[]),
    ("Packing list", Some(5), None, Some((3, None)), "Hand luggage only.", &[(true, "Camera, 35 mm"), (false, "Rain jacket"), (false, "Charger"), (false, "Umbrella that isn\u{2019}t broken")]),
    ("Call with the city planner", None, None, Some((-1, Some(960))), "Prefers the darker finish. Wants the entrance drawn at 1:50 before the 10th.", &[]),
    ("Dinner with Noor", None, None, Some((3, Some(1170))), "The small place by the bridge.", &[]),
    ("Glass quote", None, None, Some((3, None)), "Valid 30 days. Ten weeks from order, not counting January.", &[]),
];

/// The sample notes with a week of work in them. Canal Houses has columns of its own.
pub fn work() -> App {
    let mut store = Sqlite::in_memory().expect("SQLite in memory");
    let mut notes = vec![brief()];
    notes.extend(others());
    fill(&mut store, notes);
    folders(&mut store);
    let col = |id: &str, name: &str, stage| crate::stage::Column { id: id.into(), name: named(name), stage };
    use crate::stage::Stage::{Backlog, Doing, Done, Review};
    let mut f = store.folders().expect("the folders just written").into_iter().find(|f| f.id == 3).expect("the houses");
    f.columns = Some(vec![col("c1", "To measure", Backlog), col("c2", "Drawing", Doing), col("c3", "With client", Review), col("c4", "Built", Done)]);
    store.put_folder(&f).expect("a store that takes folders");
    let now = when::now();
    for (i, (title, folder, status, date, line, ticks)) in WORK.iter().enumerate() {
        let mut blocks = vec![Data::new(Kind::Title, named(title)), Data::new(Kind::Text, *line)];
        blocks.extend(ticks.iter().map(|(done, s)| todo(*done, s)));
        let mut doc = Doc::new(blocks);
        let at = now - 100_000 * (i as i64 + 1);
        let head = Head { id: 100 + i as u64, title: doc.title().into(), preview: doc.preview(), created: at, edited: at, folder: *folder,
            status: status.map(Into::into), place: i as f64, date: date.map(|(d, minute)| Date { day: when::today(crate::store::local_offset()) + d, minute: minute.map(|m| m as _) }), ..Head::default() };
        store.save(&Save { head, changes: doc.take_changes() }).expect("a store that takes notes");
    }
    canvases(&mut store);
    App::new(Box::new(store))
}

/// A building as somebody thinks about it, and a system as somebody draws it.
fn canvases(store: &mut Sqlite) {
    use crate::apps::canvas::{Canvas, words};
    for (id, name, things) in [(900, "Harbour Tower", drawn([0.0, 0.0])), (901, "How bookings work", words::read(BOOKING))] {
        store.put_canvas(&Canvas { id, name: name.into(), space: None, pos: id as f64, ..Default::default() }).expect("a store that takes canvases");
        store.put_things(id, &things, &[]).expect("a store that takes what is on them");
    }
}

/// The ground floor can stand somewhere else, for a picture of a phone.
fn drawn([x, y]: [f32; 2]) -> Vec<crate::apps::canvas::Thing> {
    use crate::apps::canvas::{Hue, Thing, What};
    let card = |x, y, wide, words: &str, hue| What::Card { at: [x, y], wide, tall: None, words: words.into(), hue };
    let arrow = |from, to, words: &str, dash| What::Arrow { from, to, words: words.into(), dash, both: false };
    let tower = [
        What::Area { at: [40.0, 40.0], size: [620.0, 430.0], name: "Outside".into(), hue: Hue::Blue },
        What::Area { at: [760.0 + x, 40.0 + y], size: [330.0, 430.0], name: "Ground floor".into(), hue: Hue::Green },
        What::Note { at: [70.0, 104.0], note: 100, room: None },
        What::Note { at: [70.0, 330.0], note: 101, room: None },
        card(400.0, 108.0, 220.0, "The darker bronze. It keeps its colour in the rain.", Hue::Yellow),
        card(400.0, 334.0, 220.0, "45 mm frame, or the line of the old windows goes", Hue::Red),
        What::Note { at: [800.0 + x, 104.0 + y], note: 103, room: None },
        card(800.0 + x, 334.0 + y, 220.0, "Who draws the extract duct?", Hue::Violet),
        What::Shape { at: [1200.0 + x, 118.0 + y], key: "approve".into(), name: "City planner".into(), sub: "Before the 10th".into(), room: None },
        arrow(3, 5, "", false),
        arrow(4, 6, "", false),
        arrow(7, 8, "", true),
        arrow(5, 6, "same finish", false),
        arrow(7, 9, "", false),
    ];
    tower.into_iter().enumerate().map(|(i, what)| Thing { id: i as u64 + 1, pos: i as f64 + 1.0, what }).collect()
}

const BOOKING: &str = "Website (Vue) -> API
Phone app -> API
[Servers]
API (Go) -> PostgreSQL: saves
API -> Redis (sessions)
API -> Queue -> Worker
Worker -> PostgreSQL
[Others]
Worker --> Stripe: payments
Worker --> Email: tickets";

/// An app with the sample notes, kept in memory only.
pub fn app() -> App {
    let mut store = Sqlite::in_memory().expect("SQLite in memory");
    let mut notes = vec![brief()];
    notes.extend(others());
    fill(&mut store, notes);
    folders(&mut store);
    App::new(Box::new(store))
}

type Scene = (&'static str, fn(&mut App));

/// The app as it is without a server, for pictures of what is free: `SANDSTONE_ALONE=1` with any scene. Nobody is signed in,
/// nothing is shared, and there is no way to. Called with everything else that waits, because a scene signs in first.
pub fn alone(s: &mut App) -> bool {
    if s.installed || s.sync.place.is_none() || !is_alone() { return false }
    leave_all(s);
    true
}

fn is_alone() -> bool {
    static ALONE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var_os("SANDSTONE_ALONE").is_some());
    *ALONE
}

/// A task in a picture of the app without a server is for nobody, and nobody else ticked it.
fn own(p: Plan) -> Plan {
    if is_alone() { Plan { who: Plan::NONE.who, given: Plan::NONE.given, by: 0, done: p.done.map(|d| (d.0, 0)), ..p } } else { p }
}

pub fn leave_all(s: &mut App) {
    (s.sync.place, s.sync.me, s.sync.trouble) = (None, None, None);
    s.sync.comments.clear();
    s.news = Default::default();
    s.beside = Default::default();
    s.agents.others.clear();
    s.agents.did.retain(|d| !crate::agents::far::is(&d.who));
    s.public = Default::default();
    // Nobody else is there to be given anything.
    for h in s.notes.iter_mut().chain(&mut s.open) { h.people.clear() }
    crate::remarks::again(s);
    s.relist();
}

/// Any scene in another theme and with another size of words, for the pictures that are looked at after a change:
/// `SANDSTONE_LOOK="moss 24"`.
fn other(s: &mut App) {
    let Ok(look) = std::env::var("SANDSTONE_LOOK") else { return };
    for x in look.split(' ') {
        match x.parse() { Ok(n) => s.set_prefs(|p, _| p.look.size = Size(n)), _ => s.set_prefs(|p, _| p.choose(x, false)) }
    }
}

fn light(s: &mut App) {
    s.set_prefs(|p, _| p.mode = Mode::Light);
    reads(s);
    other(s);
}

/// A phone shows the note that is open.
fn reads(s: &mut App) {
    if let Some(id) = s.chosen() {
        s.step(crate::phone::Stop::Note(id));
    }
}

fn dark(s: &mut App) {
    s.set_prefs(|p, _| p.mode = Mode::Dark);
    reads(s);
    other(s);
}

/// Signed in, with four others in Studio and somebody from outside in one folder. Gives the id of Studio.
pub fn together(s: &mut App) -> u64 {
    let id = spaces(s);
    let person = |id: i64, name: &str, role: Role, lets: Vec<Let>| Person { id, name: named(name), email: if role == Role::Guest { String::new() } else { format!("{}@example.com", tagged(&name.to_lowercase())) }, role, lets, ..Person::default() };
    let folder = s.folders.iter().find(|f| f.space == Some(id)).map_or(3, |f| f.id);
    s.sync.place = Some("https://example.com".into());
    s.sync.now = Now::Here;
    s.sync.me = Some(Me {
        id: 1, email: "ana@example.com".into(), name: "Ana".into(), plus: true, until: when::now() + 9 * 86_400, ends: 0, bytes: 2_100_000_000, quota: 10_000_000_000,
        spaces: vec![
            Space { id: 77, name: "Personal".into(), look: None, personal: true, role: Role::Owner, back: 0, open: true, pages: Vec::new(), people: vec![person(1, "Ana", Role::Owner, Vec::new()), person(6, "Ines", Role::Guest, vec![Let { item: 3, level: Level::Comment }])], ..Space::default() },
            Space { id: id as i64, name: named("Studio"), look: None, personal: false, role: Role::Owner, open: true, people: vec![
                person(1, "Ana", Role::Owner, Vec::new()), person(2, "Vesna", Role::Member, Vec::new()), person(3, "Pavle", Role::Member, Vec::new()), person(4, "Luka", Role::Member, Vec::new()),
                person(5, "Noor", Role::Member, Vec::new()), person(6, "Ines", Role::Guest, vec![Let { item: folder as i64, level: Level::Edit }]),
            ], ..Space::default() },
        ],
        ..Me::default()
    });
    id
}

/// Cards on the board of the first folder with people on them.
fn given(s: &mut App) {
    together(s);
    let ids: Vec<u64> = s.notes.iter().filter(|h| h.status.is_some() && h.space.is_some()).map(|h| h.id).collect();
    for (i, id) in ids.into_iter().enumerate() {
        let who: &[i64] = [&[1][..], &[2, 3], &[3], &[], &[1, 2, 3, 4, 5], &[4]][i % 6];
        who.iter().for_each(|p| s.give(id, *p, true));
    }
}

/// The same board with everything that a card can say: a picture, tags, tasks and comments.
fn full_cards(s: &mut App) {
    given(s);
    let find = |s: &App, name: &str| s.notes.iter().find(|h| h.title.starts_with(name)).map(|h| h.id);
    for (file, name) in [(77, "harbour"), (78, "stockholm")] { s.saver.write(Write::File(file, photo(name).into())) }
    let all: [(&str, Option<u64>, &[&str], (usize, usize), u64); 7] = [
        ("Facade sample", Some(77), &["bronze", "supplier"], (3, 7), 2), ("Lobby lighting", None, &["client", "electrical", "ground-floor", "second-round"], (0, 0), 0),
        ("Weekly review", None, &[], (4, 4), 0), ("Ground floor tenants", None, &["lease"], (1, 3), 5), ("Kitchens", Some(78), &["drawings"], (2, 12), 1),
        ("Measure no. 14", None, &["site"], (0, 2), 0), ("Stair handrail", None, &[], (0, 0), 1),
    ];
    for (name, picture, tags, (done, tasks), said) in all {
        let Some(id) = find(s, name) else { continue };
        s.place(id, |h| (h.picture, h.tags) = (picture, tags.iter().map(|x| tagged(x)).collect()));
        let Some(head) = s.note(id).cloned() else { continue };
        for i in 0..tasks { s.saver.write(Write::Append(Box::new(head.clone()), Data::new(Kind::Todo { level: 0, done: i < done, plan: own(Plan::NONE) }, format!("Step {}", i + 1)))) }
        for i in 0..said { remark(s, 9000 + id * 10 + i, id, 2, 5, None, &[], "Can we see both?") }
    }
    s.ask_tasks();
}

/// A café that runs on lists: tasks with people, days and repeats, on the page of all tasks or in their note.
/// Gives the first of its notes, with what is in it.
fn plans(s: &mut App, note: bool) -> (u64, Vec<Data>) {
    page(s, Page::One(Id::Tasks));
    let space = together(s);
    let (now, today) = (when::now(), s.wall().day());
    let wd = |d: i32| 1u8 << when::weekday(i64::from(d));
    let task = |level: u8, words: &str, plan: Plan| Data::new(Kind::Todo { level, done: plan.done.is_some() && plan.every.is_none(), plan: own(plan) }, words);
    let p = |day: i32, who: &[i64]| {
        let mut p = Plan { day: Some(today + day), by: i64::from(who.iter().any(|w| *w != 1)), ..Plan::NONE };
        who.iter().for_each(|w| { p.give(*w, true); });
        p
    };
    let ticked = |by: i64, ago: i64| Plan { done: Some((now - ago, by)), ..Plan::NONE };
    let every = |x: Plan, e: Every| Plan { every: Some(e), ..x };
    let notes: Vec<(&str, Vec<Data>)> = vec![
        ("Opening and closing", vec![
            Data::new(Kind::Text, "Whoever is first in opens. The list is empty again every morning."),
            task(0, "Open the café", every(p(0, &[2]), Every::Days(1))), task(1, "Lights, music, terrace", ticked(2, 60)), task(1, "Dial in the grinder", ticked(2, 20)), task(1, "Fill the pastry case", Plan::NONE), task(1, "Count the till", Plan { who: [3, 0, 0, 0], ..Plan::NONE }),
            Data::new(Kind::Heading, "Every so often"),
            task(0, "Clean the oven", every(Plan { minute: Some(16 * 60), ..p(0, &[3]) }, Every::Weeks(1, wd(today)))),
            task(0, "Descale the machine", every(p(23, &[]), Every::After(6, crate::plan::Unit::Month))),
            task(0, "Order beans", every(p(2, &[1]), Every::Weeks(2, wd(today + 2)))),
        ]),
        ("Spring menu", vec![
            task(0, "Send the prices to the printer", p(-2, &[1])), task(0, "Taste the rhubarb cake", p(1, &[2, 4])), task(0, "Photos for the window", Plan { minute: Some(570), ..p(5, &[5]) }), task(0, "Decide on oat or soy", Plan::NONE),
            task(0, "Print the new menu", Plan { done: Some((now - 1_500, 2)), ..p(-1, &[2]) }),
        ]),
    ];
    let mut first: Option<(Head, Vec<Data>)> = None;
    for (i, (title, body)) in notes.into_iter().enumerate() {
        let head = Head { id: 900 + i as u64, title: title.into(), created: now, edited: now - i as i64, space: Some(space), ..Head::default() };
        let all: Vec<Data> = std::iter::once(Data::new(Kind::Title, title)).chain(body).collect();
        first.get_or_insert_with(|| (head.clone(), all.clone()));
        s.notes.insert(i, head.clone());
        s.saver.save(crate::store::Save { head, changes: crate::doc::Changes { written: all.into_iter().enumerate().map(|(i, d)| (d, i as f64)).collect(), removed: Vec::new() } });
    }
    s.saver.settle(std::time::Duration::from_secs(5));
    s.relist();
    let gives = first.as_ref().map(|(h, all)| (h.id, all.clone())).unwrap_or_default();
    if note {
        s.apps.page = Page::Notes;
        if let Some((h, all)) = first {
            s.open_note(h.id);
            (s.open, s.doc, s.loading) = (Some(h), Doc::new(all), None);
        }
        reads(s);
    } else {
        s.ask_tasks();
    }
    gives
}

/// The task with these words, on the page.
/// A task of those in the list, whose note isn't open.
fn listed(s: &mut App, words: &str) -> (u64, u64) {
    let (note, all) = plans(s, false);
    (note, all.iter().find(|d| d.text == words).map_or(0, |d| d.id))
}

fn task_id(s: &App, words: &str) -> Option<(u64, u64)> {
    s.doc.blocks().iter().find(|b| b.edit.text == words).and_then(|b| Some((s.open.as_ref()?.id, b.id)))
}

fn wedding(s: &App) -> u64 {
    s.folders.iter().find(|f| f.name == "Mila and Jonas").map_or(0, |f| f.id)
}

/// Somebody who plans weddings, with one couple as a guest in their own folder.
pub fn project(s: &mut App) {
    use crate::project::Health;
    let space = together(s);
    let (now, today) = (when::now(), s.wall().day());
    let place = |s: &mut App, name: &str, h: Health, color: &str| {
        let id = s.add_folder_to(name, None, Some(space));
        s.change_folder(id, |f| (f.project, f.color) = (Some(h), Some(color.into())));
        id
    };
    let mila = place(s, "Mila and Jonas", Health::Careful, "#b5486b");
    let eva = place(s, "Eva and Luka", Health::Fine, "#3b74d1");
    let company = place(s, "Oak Hill summer party", Health::Unsaid, "#3d8a5a");
    let old = place(s, "Sara and Tom", Health::Fine, "#c47a1a");
    for (id, day) in [(mila, 159), (eva, 284), (company, 41), (old, -22)] { s.change_folder(id, |f| f.due = Some(today + day)) }
    if let Some(x) = s.sync.me.as_mut().and_then(|m| m.spaces.iter_mut().find(|x| x.id == space as i64)) {
        x.people.push(Person { id: 7, name: "Mila".into(), role: Role::Guest, lets: vec![Let { item: mila as i64, level: Level::Edit }], ..Person::default() });
    }
    let task = |words: &str, day: Option<i32>, who: &[i64]| {
        let mut p = Plan { day: day.map(|d| today + d), by: i64::from(who.iter().any(|w| *w != 1)), ..Plan::NONE };
        who.iter().for_each(|w| { p.give(*w, true); });
        Data::new(Kind::Todo { level: 0, done: false, plan: own(p) }, words)
    };
    let file = |name: &str, end: &str, size: u64| Data::new(Kind::File(crate::files::Att { file: 8_000 + size, size, end: crate::files::End::new(end).unwrap_or_default() }), name);
    let notes: Vec<(&str, u64, Option<(i32, Option<u16>)>, Option<&str>, Vec<Data>)> = vec![
        ("The day", mila, Some((159, Some(14 * 60))), None, vec![Data::new(Kind::Text, "Garden first, barn if it rains.")]),
        ("Tasting with the caterer", mila, Some((6, Some(17 * 60))), Some("doing"), vec![Data::new(Kind::Text, "Two menus, one without fish."), file("Menu, second version", "pdf", 184_000)]),
        ("Flowers", mila, None, Some("todo"), vec![task("Pay the florist\u{2019}s deposit", Some(-3), &[2]), task("Choose peonies or ranunculus", Some(9), &[7]), file("Moodboard", "png", 2_400_000)]),
        ("Guests", mila, None, Some("todo"), vec![task("Send the final guest list", Some(-1), &[7]), task("Who sits next to Aunt Vera?", None, &[7]), task("Book the minibus from the station", Some(12), &[1])]),
        ("Venue contract", mila, None, Some("done"), vec![file("Contract, signed", "pdf", 640_000)]),
        ("The day", eva, Some((284, None)), None, vec![task("Visit the vineyard", Some(20), &[1])]),
        ("Party", company, Some((41, Some(18 * 60))), None, vec![task("Confirm the band", Some(-5), &[3]), task("Tents or not", Some(2), &[1])]),
        ("The day", old, Some((-22, None)), None, vec![Data::new(Kind::Text, "Thank-you notes went out.")]),
    ];
    for (i, (name, folder, date, status, body)) in notes.into_iter().enumerate() {
        let head = Head { id: 950 + i as u64, title: name.into(), preview: body.first().map(|d| d.text.clone()).unwrap_or_default(), created: now, edited: now - i as i64 * 4000, space: Some(space), folder: Some(folder),
            status: status.map(Into::into), date: date.map(|(d, minute)| Date { day: i64::from(today + d), minute }), ..Head::default() };
        let all = std::iter::once(Data::new(Kind::Title, name)).chain(body);
        s.notes.insert(i, head.clone());
        s.saver.save(crate::store::Save { head, changes: crate::doc::Changes { written: all.enumerate().map(|(i, d)| (d, i as f64)).collect(), removed: Vec::new() } });
    }
    s.notes.sort_by_key(|h| std::cmp::Reverse(h.edited));
    s.saver.settle(std::time::Duration::from_secs(5));
    s.relist();
}

/// What was written about how the first wedding goes: three of them, the last one an hour ago.
pub fn updates(s: &mut App) {
    use crate::project::{Health, Update};
    project(s);
    let Some((folder, space)) = s.folders.iter().find(|f| f.name == "Mila and Jonas").map(|f| (f.id, f.space)) else { return };
    let now = when::now();
    for (i, (health, by, ago, words)) in [
        (Health::Careful, 2, 3_600, "The florist wants her deposit by Friday, and the guest list is a week late. The barn and the caterer are booked, so if both arrive this week we are fine."),
        (Health::Fine, 1, 6 * 86_400, "Tasting is set. Two menus, one without fish."),
        (Health::Fine, 3, 16 * 86_400, "Contract with the barn is signed."),
    ].into_iter().enumerate() {
        let title = format!("Update, {}", when::day_words(when::today(s.offset) - ago / 86_400, 0));
        let head = Head { id: 960 + i as u64, title: title.clone(), preview: words.into(), created: now - ago, edited: now - ago, space, folder: Some(folder), update: Some(Update { health, by, at: now - ago }), ..Head::default() };
        s.notes.push(head.clone());
        s.saver.save(crate::store::Save { head, changes: crate::doc::Changes { written: vec![(Data::new(Kind::Title, title), 0.0), (Data::new(Kind::Text, words), 1.0)], removed: Vec::new() } });
    }
    s.notes.sort_by_key(|h| std::cmp::Reverse(h.edited));
    s.saver.settle(std::time::Duration::from_secs(5));
    s.relist();
}

/// The people around those weddings, and lines that name them. The florist is 970.
pub fn vendors(s: &mut App) {
    use crate::who::Card;
    project(s);
    s.add_app(Id::People);
    let (now, today) = (when::now(), s.wall().day());
    let space = s.folders.iter().find(|f| f.name == "Mila and Jonas").and_then(|f| f.space);
    let at = |s: &App, name: &str| s.folders.iter().find(|f| f.name == name).map(|f| f.id);
    let put = |s: &mut App, head: Head, blocks: Vec<Data>| {
        let all = std::iter::once(Data::new(Kind::Title, head.title.clone())).chain(blocks);
        s.notes.insert(0, head.clone());
        s.saver.save(crate::store::Save { head, changes: crate::doc::Changes { written: all.enumerate().map(|(i, d)| (d, i as f64)).collect(), removed: Vec::new() } });
    };
    let all = [
        ("Rosa Bloom", "Florist", "+381 60 123 4567", "rosa@bloom.example", "Grows her own peonies until the middle of June. Pays back half when a date moves."),
        ("Bojan Ili\u{107}", "Barn at Oak Hill", "+381 63 555 010", "", "Gate code changes every season, so call the day before."),
        ("Lena Marsh", "Photographer", "", "lena@marsh.example", ""),
        ("The Harbour Quartet", "Strings, four people", "+381 64 200 300", "play@harbour.example", ""),
        ("Vera Novak", "", "+381 11 303 404", "", "Mila\u{2019}s aunt."),
        ("Tomas Reid", "Caterer", "+381 60 777 120", "tomas@reid.example", ""),
        ("Ines Duval", "Hair and makeup", "", "", ""),
    ];
    for (i, (name, does, phone, mail, words)) in all.into_iter().enumerate() {
        put(s, Head { id: 970 + i as u64, title: name.into(), preview: words.into(), created: now, edited: now - 90_000 - i as i64 * 7000, space, card: Some(Box::new(Card::new(does, phone, mail))), ..Head::default() }, vec![Data::new(Kind::Text, words)]);
    }
    let named = |kind: Kind, before: &str, id: u64, name: &str, after: &str| {
        Data::new(kind, format!("{before}{name}{after}")).marked(vec![rune::MarkRange::new(before.len()..before.len() + name.len(), rune::Mark::Link(crate::links::address(id)))])
    };
    let task = |day: i32| Kind::Todo { level: 0, done: false, plan: Plan { day: Some(today + day), by: 1, ..Plan::NONE } };
    let cell = |col: u8, head: bool, w: &str| Data::new(Kind::Cell(crate::tables::Cell { cols: 3, col, head, side: false }), w);
    let row = |id: u64, name: &str, what: &str, sum: &str| vec![named(Kind::Cell(crate::tables::Cell { cols: 3, col: 0, head: false, side: false }), "", id, name, ""), cell(1, false, what), cell(2, false, sum)];
    let mut budget = vec![cell(0, true, "Who"), cell(1, true, "What"), cell(2, true, "Agreed")];
    budget.extend(row(970, "Rosa Bloom", "Arch and twelve tables", "\u{20ac}2,400"));
    budget.extend(row(975, "Tomas Reid", "Dinner for ninety", "\u{20ac}6,300"));
    for (id, name, folder, date, blocks) in [
        (980, "Budget", "Mila and Jonas", None, budget),
        (981, "Call about the arch", "Mila and Jonas", Some(-4), vec![named(Kind::Text, "", 970, "Rosa Bloom", " says ranunculus hold better in the heat, and the arch needs two people to carry."), named(task(2), "Send ", 970, "Rosa Bloom", " the size of the barn door")]),
        (982, "Vendors we liked", "Eva and Luka", None, vec![named(Kind::Bullet(0), "", 970, "Rosa Bloom", ", on time and calm"), named(Kind::Bullet(0), "", 973, "The Harbour Quartet", ", plays outside if it is dry"), named(task(11), "Ask ", 970, "Rosa Bloom", " about September")]),
    ] {
        let preview = crate::doc::preview(std::iter::once((Kind::Title, name)).chain(blocks.iter().map(|d: &Data| (d.kind, d.text.as_str()))));
        put(s, Head { id, title: name.into(), preview, created: now, edited: now - (id as i64 - 979) * 5000, space, folder: at(s, folder), date: date.map(|d| Date { day: i64::from(today + d), minute: None }), ..Head::default() }, blocks);
    }
    s.notes.sort_by_key(|h| std::cmp::Reverse(h.edited));
    s.saver.settle(std::time::Duration::from_secs(5));
    s.relist();
}

fn florist(s: &mut App) {
    vendors(s);
    s.look_in(Scope::All);
    s.open_note(970);
    crate::who::ask_for_picture(s, 970);
    s.saver.settle(std::time::Duration::from_secs(5));
}

fn contacts(s: &mut App) {
    vendors(s);
    let names = ["Aleksa Tosi\u{107}", "Bakery on the corner", "Bojan Ili\u{107}", "Dr. Hana Weiss", "Emil", "Ferry office", "Grandma", "Katarina, school", "Marko Plumber", "Nadia Park", "Oskar Lind", "Petra Holm", "Rosa Bloom"];
    let body: String = names.iter().enumerate().map(|(i, n)| format!("BEGIN:VCARD\nVERSION:3.0\nFN:{}\nTEL;TYPE=CELL:+381 60 55 {:02}\nEND:VCARD\n", n.replace(',', "\\,"), i * 7)).collect();
    let file = std::env::temp_dir().join(format!("sandstone-contacts-{}.vcf", std::process::id()));
    let _ = std::fs::write(&file, body);
    crate::who::read(s, &file, &mut Tx::default());
    let _ = std::fs::remove_file(&file);
    crate::who::tick_for_picture(s, &[1, 8]);
}

/// A new project from Harbour Tower.
fn starter(s: &mut App) {
    let look = s.prefs.clone();
    *s = work();
    s.set_prefs(|p, _| *p = look);
    s.step(crate::phone::Stop::Home);
    let Some(id) = tower(s) else { return };
    crate::starter::open(s, id, &mut Tx::default());
    if let Some(Over::Starter(w)) = &mut s.over {
        w.name = TextEdit::new("Mill Street");
        w.day = crate::ui::typing("in 3 months");
    }
}

/// Two notes and a project that were saved as templates.
fn templated(s: &mut App) {
    project(s);
    let tx = &mut Tx::default();
    let id = wedding(s);
    crate::templates::save_folder(s, id, tx);
    let some: Vec<u64> = s.notes.iter().filter(|h| h.trashed.is_none() && h.card.is_none() && h.date.is_none() && !s.is_template(h.folder)).map(|h| h.id).take(2).collect();
    for n in some { crate::templates::save_note(s, n, tx) }
    s.toast = None;
}

/// The window with templates, and the one called `key` picked.
fn templates(s: &mut App, key: &'static str) {
    let tx = &mut Tx::default();
    let projects = crate::templates::READY.iter().any(|r| r.key == key && r.days.is_some());
    crate::templates::open(s, projects, tx);
    crate::templates::pick(s, crate::templates::Pick::Ready(key), tx);
}

/// Something in the hand of whoever looks.
fn hand(s: &mut App, what: crate::drag::What, words: &str, at: [f32; 2]) {
    let finger = s.phone.get().then_some([at[0], at[1] - 200.0]);
    s.hand = Some(crate::drag::Hand { what, from: at, grab: None, time: None, words: words.into(), at, still: false, finger, rolled: 0.0, turned: 0.0, dx: 16.0, down: false });
}

/// What others did since yesterday. Without `n` nothing is new.
fn news(s: &mut App, n: usize) {
    let id = together(s);
    let now = when::now();
    let work: Vec<u64> = s.notes.iter().filter(|h| h.space == Some(id)).map(|h| h.id).collect();
    let said = |i: u64, note: u64, by: i64, ago: i64, words: &str, to: Option<u64>| {
        let mut data: crate::sync::wire::Data = [("text".to_owned(), rune_json::to_string(&rune_json::Value::from(words)).unwrap_or_default())].into();
        if let Some(t) = to { data.insert("to".into(), format!("\"{t:x}\"")); }
        crate::sync::book::Comment { id: i, note, by, at: now - ago, data }
    };
    s.sync.comments = vec![
        said(1, 1, 1, 90_000, "Is this still the number we use?", None), said(2, 1, 2, 2_400, "It is. The city confirmed it on Friday, and I have it in writing.", Some(1)),
        said(3, work[1 % work.len()], 3, 9_000, "Can we see both finishes at the same time?", None), said(4, work[0], 4, 200_000, "I moved this up, the supplier needs an answer", None),
    ];
    s.place(work[1 % work.len()], |h| h.people = vec![crate::store::Given { who: 1, by: 2, at: now - 5_000 }]);
    s.news = Default::default();
    crate::news::told(s, &[(0, now - 20_000)], true);
    let lines: Vec<u64> = s.doc.blocks().iter().skip(1).map(|b| b.id).collect();
    for (i, x) in work.iter().take(n).enumerate() {
        crate::news::came(s, &crate::sync::book::Fresh { item: *x, by: 2 + (i % 3) as i64, at: now - 900 * (i as i64 + 1), lines: lines.iter().copied().skip(3).step_by(3).take(3).collect() });
    }
}

/// The first note can be read by anybody with the link.
fn public(s: &mut App) {
    if s.sync.place.is_none() {
        s.sync.place = Some("https://usesandstone.com".into());
    }
    for x in s.sync.me.iter_mut().flat_map(|m| &mut m.spaces).filter(|x| !x.personal) {
        x.pages.push(crate::sync::wire::Page { item: 1, slug: "k3zkdram7ddfg3qa".into(), found: false });
    }
}

/// A comment by somebody, `ago` minutes ago. An answer when `to` is another one.
fn remark(s: &mut App, id: u64, note: u64, by: i64, ago: i64, to: Option<u64>, about: &[(&str, &str)], words: &str) {
    let q = |x: &str| rune_json::to_string(&rune_json::Value::from(x)).unwrap_or_default();
    let mut data: std::collections::BTreeMap<String, String> = about.iter().map(|(k, v)| ((*k).to_owned(), q(v))).collect();
    data.insert("text".into(), q(words));
    if let Some(to) = to {
        data.insert("to".into(), q(&format!("{to:x}")));
    }
    s.sync.comments.push(crate::sync::book::Comment { id, note, by, at: when::now() - ago * 60, data });
}

/// Three threads on the first note, one of them settled.
fn remarks(s: &mut App) {
    if s.me().is_none() {
        together(s);
    }
    let block = |s: &App, words: &str| s.doc.blocks().iter().find(|b| b.edit.text.contains(words)).map(|b| format!("{:x}", b.id)).unwrap_or_default();
    let (a, b, c) = (block(s, "bronze screen"), block(s, "traffic consultant"), block(s, "window supplier"));
    remark(s, 70, 1, 2, 190, None, &[("words", "the bronze screen stays"), ("block", &a)], "Did they put that in writing? The last committee changed its mind twice.");
    remark(s, 71, 1, 3, 160, Some(70), &[], "Yes, page 4 of the minutes.");
    remark(s, 72, 1, 1, 24, Some(70), &[], "Good. I\u{2019}ll quote it in the submission.");
    remark(s, 73, 1, 4, 60 * 26, None, &[("words", "traffic consultant"), ("block", &b)], "They answer faster by phone.");
    remark(s, 74, 1, 5, 60 * 50, None, &[("words", "window supplier"), ("block", &c)], "Which of the three?");
    s.sync.comments.last_mut().expect("a comment").data.insert("done".into(), "true".into());
    crate::remarks::again(s);
}

/// The words of the first paragraph that a comment could be about, selected.
fn chosen(s: &mut App) {
    let b = &s.doc.blocks()[1];
    let (id, at) = (b.id, b.edit.text.find("Budget is fixed").unwrap_or(0));
    s.doc.select(crate::doc::Sel { anchor: crate::doc::Pos { id, at }, head: crate::doc::Pos { id, at: at + 15 } }, false);
    s.hang_stale = true;
}

/// Three others are in the note: one writes, one has some words selected, one is just there.
fn beside(s: &mut App) {
    together(s);
    crate::beside::pretend(s, 2, Some((1, 48, 48)), Vec::new());
    crate::beside::pretend(s, 3, Some((9, 13, 20)), Vec::new());
    crate::beside::pretend(s, 5, None, Vec::new());
}

fn account(s: &mut App, step: Step, words: &str) {
    let day = when::now();
    let device = |id, name: &str, ago: i64| Device { id, name: name.into(), seen: day - ago * 86_400, this: id == 1 };
    s.sync.devices = vec![device(1, "Ana\u{2019}s laptop", 0), device(2, "Studio computer", 1), device(3, "Phone", 12)];
    s.over = Some(Over::Account(Box::new(Account { email: "ana@example.com".into(), ..Account::at(step, words) })));
}

/// The letters of a key that is always the same.
fn some_key(n: u8) -> crate::lock::Public { crate::lock::Pair::of(&crate::lock::Key::from(&[n; 32]).unwrap()).public }

/// Somebody with keys, and what this device knows of them.
fn keyed(s: &mut App) -> &mut crate::sync::wire::Me {
    together(s);
    let me = s.sync.me.as_mut().unwrap();
    (me.public, me.saved) = (Some(some_key(1)), true);
    me
}

fn helped(s: &mut App) {
    keyed(s).helper = Some(crate::sync::wire::Helper { name: "Vesna".into(), email: "vesna@example.com".into(), public: Some(some_key(2)) });
}

fn door(name: &str, help: bool) -> crate::sync::wire::Door {
    crate::sync::wire::Door { id: 9, device: 4, name: name.into(), email: "vesna@example.com".into(), public: Some(some_key(3)), person: help.then(|| some_key(2)), help, ..Default::default() }
}

/// This device waits for another one.
fn dark_here(s: &mut App) {
    helped(s);
    let me = s.sync.me.as_mut().unwrap();
    me.doors = vec![door("Phone", false)];
    s.sync.held = crate::sync::keys::Held { dark: true, letters: Some(some_key(3).letters(&some_key(1))), ..Default::default() };
}

fn safe(s: &mut App, step: crate::safe::Step, words: &str) {
    s.over = Some(Over::Safe(Box::new(crate::safe::Safe { step, edit: rune::TextEdit::new(words), ..Default::default() })));
}

fn paper(s: &mut App) { if let Some(m) = &mut s.sync.me { m.saved = false } s.sync.held.paper = Some("YPRK-2TBG-ANS9-JAF7-QGBD-5SKB-CJ0A-S0B1".into()) }

/// Somebody in a space, or an agent as 0, whose key nobody has seen.
fn strange(s: &mut App, agent: bool) {
    let me = keyed(s);
    let x = if agent {
        me.agents = vec![crate::sync::wire::Far { id: 77, name: "Claude".into(), live: true, web: true, public: Some(some_key(5)), ..Default::default() }];
        (0, 77)
    } else {
        let space = me.spaces.iter_mut().find(|x| !x.personal).unwrap();
        let p = space.people.iter_mut().find(|p| p.id != me.id).unwrap();
        p.public = Some(some_key(6));
        (space.id, p.id)
    };
    s.sync.held.strangers = vec![x];
    s.safe.odd = true;
}

/// An agent on the web that is to read as much as fits on one card.
fn strange_with_much(s: &mut App) {
    use crate::sync::wire::Rule;
    strange(s, true);
    let own = s.me().and_then(|m| m.personal()).unwrap_or(0);
    let mut rules = vec![Rule { space: own, item: 0, level: crate::agents::Level::Read }];
    rules.extend(s.folders.iter().filter(|f| f.space.is_none()).map(|f| Rule { space: own, item: f.id as i64, level: crate::agents::Level::Read }));
    let me = s.sync.me.as_mut().unwrap();
    me.agents[0].name = "The assistant of the whole studio".into();
    me.agents[0].rules = rules;
}

/// Agents elsewhere, and one folder that they are never sent.
fn afar_but(s: &mut App) {
    use crate::{agents::Level, sync::wire::Rule};
    afar(s);
    let (space, folder) = s.folders.iter().find_map(|f| Some((f.space? as i64, f.id as i64))).unwrap();
    if let Some(me) = &mut s.sync.me {
        for a in &mut me.agents { if a.rules.iter().any(|r| r.space == space && r.level > Level::Off) { a.rules.push(Rule { space, item: folder, level: Level::Off }) } }
    }
    let me = s.sync.me.clone();
    crate::agents::far::met(s, me.as_ref());
}

/// Studio with a private folder in it that Pavle and Vesna are let into, and different things that its members may do. Gives both ids.
fn hidden(s: &mut App) -> (u64, u64) {
    let id = together(s);
    s.enter(crate::spaces::Within::Only(Some(id)));
    let f = s.add_private(&named("Numbers"), Some(id)).expect("Ana owns it");
    let x = s.folder(f).and_then(|f| f.space).expect("a space of its own");
    s.add_folder_to(&named("Salaries"), Some(f), Some(x));
    if let Some(n) = s.notes.iter().find(|h| h.space == Some(id)).map(|h| h.id) { s.place(n, |h| (h.space, h.folder) = (Some(x), Some(f))); }
    let me = s.sync.me.as_mut().unwrap();
    let around = me.spaces.iter_mut().find(|y| y.id == id as i64).unwrap();
    for p in &mut around.people { p.level = match p.id { 3 => Level::Read, 4 => Level::Comment, _ => p.level } }
    let mut people: Vec<Person> = around.people.iter().filter(|p| p.id < 4).cloned().collect();
    people[1].level = Level::Edit;
    let own = Space { id: x as i64, name: named("Numbers"), look: None, role: Role::Owner, open: true, within: id as i64, people, ..Space::default() };
    me.spaces.push(own);
    s.unfolded.insert(f);
    (id, x)
}

/// The same for somebody who is a member of it.
fn as_member(s: &mut App, level: Level) -> (u64, u64) {
    let ids = hidden(s);
    for x in s.sync.me.as_mut().unwrap().spaces.iter_mut().filter(|x| !x.personal) {
        (x.role, x.level) = (Role::Member, level);
        for p in &mut x.people { match p.id { 1 => (p.role, p.level) = (Role::Member, level), 2 => p.role = Role::Owner, _ => {} } }
    }
    ids
}

fn folder_menu(s: &mut App, id: u64) {
    s.menu = Some(Menu::Folder { id, at: At::Key(format!("folder{id:x}")) });
}

/// The people of a space, with the letters of one of them.
fn lettered(s: &mut App) {
    let id = together(s);
    let me = s.sync.me.as_mut().unwrap();
    let who = me.id;
    let p = me.spaces.iter_mut().find(|x| x.id == id as i64).unwrap().people.iter_mut().find(|p| p.id != who).unwrap();
    p.public = Some(some_key(6));
    let who = p.id;
    people(s, id);
    if let Some(Over::People(x)) = &mut s.over { x.open = Some(who) }
}

/// Ana with three addresses, one of them of the Studio, and who pays for that.
fn addressed(s: &mut App, role: Role, bill: Option<crate::sync::wire::Bill>) -> u64 {
    let id = together(s);
    let me = s.sync.me.as_mut().unwrap();
    me.emails = [&me.email[..], &named("ana@studio.example"), "ana.k@a-rather-long-name-of-a-company.example"].map(String::from).to_vec();
    let to = me.emails[1].clone();
    let x = me.spaces.iter_mut().find(|x| x.id == id as i64).unwrap();
    (x.role, x.bill, x.paid, x.seen_as) = (role, bill, bill.is_some_and(|b| b.until > when::now()), to);
    x.people[0].email = x.seen_as.clone();
    if role != Role::Owner {
        for p in &mut x.people { p.role = match p.id { 2 => Role::Owner, 1 => role, _ => p.role } }
        (x.paid, x.bill) = (true, None);
    }
    id
}

fn bill(ends: i64, other: bool) -> Option<crate::sync::wire::Bill> {
    Some(crate::sync::wire::Bill { until: when::now() + 12 * 86_400, ends: if ends > 0 { when::now() + 12 * 86_400 } else { 0 }, seats: 4, due: false, other })
}

/// The same after the card was refused, and the days that everybody could still write are over.
fn refused(s: &mut App, space: u64) {
    for x in &mut s.sync.me.as_mut().unwrap().spaces {
        if x.id == space as i64 { (x.paid, x.open) = (false, false); if let Some(b) = &mut x.bill { b.due = true } }
    }
}

/// Somebody with an account who didn't pay, and is in nobody else's space.
fn free(s: &mut App) {
    let me = s.sync.me.as_mut().unwrap();
    (me.plus, me.until, me.ends) = (false, 0, 0);
    me.spaces.retain(|x| x.personal);
}

fn wrong(s: &mut App, words: &str) {
    if let Some(Over::Account(a)) = &mut s.over { a.wrong = Some(words.into()) }
}

fn share(s: &mut App, what: What, words: &str) {
    let mut x = Share::of(what);
    x.edit = rune::TextEdit::new(words);
    x.sent = vec![Sent { id: 1, email: "marko@example.com".into(), item: 3, level: Some(Level::Read) }];
    if let What::Folder(id) = what { s.go(Scope::Folder(id)) }
    s.menu = Some(Menu::Share { x: Box::new(x), at: At::Key(if matches!(what, What::Folder(_)) { "folder-menu" } else { "share" }.into()) });
}

fn people(s: &mut App, id: u64) {
    let mut x = Share::of(What::Space(id));
    x.sent = vec![Sent { id: 1, email: "marko@example.com".into(), item: 0, level: None }];
    s.over = Some(Over::People(Box::new(x)));
}

fn invited(s: &mut App) {
    let one = |id, space: &str, by: &str, level: &str, kind: &str, name: &str| Invite { id, space: space.into(), by: by.into(), level: level.into(), kind: kind.into(), name: name.into(), ..Invite::default() };
    s.sync.me.as_mut().unwrap().invites = vec![one(1, "Rowing club", "Teo, teo@example.com", "member", "space", ""), one(2, "Personal", "Mina, mina@example.com", "comment", "folder", "Wedding")];
}

/// Vesna lets Ana into Harbour Tower, and Ana may do only this there.
pub fn guest(s: &mut App, level: Level) {
    let id = together(s) as i64;
    let folder = s.folders.iter().find(|f| f.space == Some(id as u64)).map_or(3, |f| f.id);
    if let Some(x) = s.sync.me.as_mut().and_then(|m| m.spaces.iter_mut().find(|x| x.id == id)) {
        (x.role, x.lets) = (Role::Guest, vec![Let { item: folder as i64, level }]);
        x.people.retain(|p| p.id < 3);
        for p in &mut x.people {
            (p.role, p.email) = (if p.id == 2 { Role::Owner } else { Role::Guest }, String::new());
        }
    }
}

/// States for pictures: `--snap out.png --scene dark`.
/// The caret in the title, and then these keys.
fn vim(s: &mut App, keys: &str) {
    s.set_prefs(|p, _| p.vim = true);
    let id = s.doc.blocks()[0].id;
    s.doc.caret(id, 0);
    crate::vim::play(s, keys);
}

fn shortcuts(s: &mut App, tab: Tab, word: &str, waits: Option<&'static str>) {
    s.over = Some(crate::over::Over::Keys(Box::new(crate::shortcuts::Shortcuts { edit: rune::TextEdit::new(word), tab, waits: waits.map(|id| (id, String::new())) })));
}

fn first(s: &mut App) {
    s.notes.clear();
    s.folders.clear();
    s.spaces.clear();
    s.open = None;
    s.relist();
}

fn left() -> Vec<String> {
    ["Encrypted words in \u{201c}Router and alarm codes\u{201d}. Decrypt them in Evernote and copy them over", "Summer in Kotor.mov, a file over 900 MB"].map(str::to_owned).to_vec()
}

/// Two agents, and what they did.
fn agents(s: &mut App, tab: crate::agents::Tab) {
    use crate::agents::{Agent, Level, Spot};
    use crate::store::{Back, Did};
    page(s, Page::Agents);
    let now = when::now();
    let one = |id: &str, name: &str, ago: i64, levels: Vec<(Spot, Level)>| Agent { id: id.into(), name: name.into(), on: true, seen: Some(now - ago), levels, free: Vec::new(), ..Default::default() };
    s.agents.home = Some("/home/me".into());
    s.agents.all = vec![
        Agent { free: vec![("notes_tag".into(), Spot::Folder(2))], ..one("claude", "Claude", 240, vec![(Spot::Space(None), Level::Ask), (Spot::Folder(2), Level::Change), (Spot::Folder(5), Level::Off)]) },
        one("openai", "Codex", 100_000, vec![(Spot::Space(None), Level::Read)]),
    ];
    let line = |i: u64, ago: i64, who: &str, words: &str, place: &str, no: Option<&str>, back: Back| Did {
        id: i, at: now - ago, who: who.into(), acts: "notes_read".into(), words: words.into(), place: place.into(), no: no.map(Into::into), read: 0, back, undo: None,
    };
    s.agents.did = vec![
        line(9, 240, "claude", "Moved 3 cards to Review", "Harbour Tower", None, Back::Can),
        line(8, 300, "claude", "Read 11 notes", "Harbour Tower", None, Back::None),
        line(7, 2_400, "claude", "Added Glass quote, second round", "Harbour Tower", None, Back::Undone),
        line(6, 90_000, "openai", "Move to a folder", "", Some("Not allowed. Codex can only read Canal Houses"), Back::None),
        line(5, 91_000, "openai", "Searched for \u{201c}extract duct\u{201d}", "", None, Back::None),
        line(4, 400_000, "claude", "Changed Ground floor tenants", "Harbour Tower", None, Back::Can),
    ];
    s.agents.tab = tab;
}

/// The same for somebody with an account, with two that are elsewhere.
fn afar(s: &mut App) {
    use crate::agents::{Level, far::id};
    use crate::store::{Back, Did};
    use crate::sync::wire::{Far, Rule};
    agents(s, Tab2::Who);
    let studio = together(s) as i64;
    s.apps.page = Page::Agents;
    let now = when::now();
    let one = |n: i64, name: &str, kind: &str, web: bool, ago: i64, place: &str, rules: Vec<(i64, Level)>| Far {
        id: n, name: name.into(), kind: kind.into(), web, live: true, seen: now - ago, place: place.into(), rules: rules.into_iter().map(|(space, level)| Rule { space, item: 0, level }).collect(), ..Far::default()
    };
    if let Some(me) = &mut s.sync.me {
        me.on_web = true;
        me.agents = vec![one(41, "Claude on the build machine", "claude", false, 40, "build-1", vec![(studio, Level::Change)]), one(42, "ChatGPT", "openai", true, 7_000, "", vec![(77, Level::Ask), (studio, Level::Read)])];
    }
    let me = s.sync.me.clone();
    crate::agents::far::met(s, me.as_ref());
    s.agents.did.insert(0, Did { id: 20, at: now - 40, who: id(41), acts: "notes_write".into(), words: "Changed Release plan".into(), place: "Studio".into(), no: None, read: 0, back: Back::Can, undo: None });
}

/// The key of a new one, which works nowhere.
fn made(s: &mut App) {
    use crate::agents::key::{Key, Step};
    s.over = Some(Over::Key(Box::new(Key::at(Step::Made { name: "Claude on the build machine".into(), key: format!("sand_{}", "example".repeat(6)) }))));
}

/// One of them asks for this.
fn asks(s: &mut App, tool: &str, wants: &str, why: &str, show: Vec<crate::agents::ops::Line>) {
    let p = crate::agents::ops::Plan { wants: wants.into(), why: why.into(), spots: vec![(None, Some(2))], show, ..Default::default() };
    let a = crate::agents::new_ask(1, "claude", crate::agents::acts::get(tool).expect("an action"), &p, "Harbour Tower".into(), crate::agents::To::Here(std::sync::mpsc::channel().0));
    s.agents.asks.push(a);
}

fn cards() -> Vec<crate::agents::ops::Line> {
    use crate::{agents::ops::Line, stage::Stage};
    ["Facade sample", "Window supplier", "Planning drawings"].map(|t| Line::Card(t.into(), Some(Stage::Doing), Stage::Review, "Review".into())).to_vec()
}

fn words_changed() -> Vec<crate::agents::ops::Line> {
    use crate::agents::ops::Line::{Added, Gone};
    vec![Gone("Three quotes. The cheapest can\u{2019}t do the 45 mm frame, so it is between the other two.".into()), Added("Two quotes are left. Both can do the 45 mm frame, and Graz is a week faster.".into()), Added("\u{2610} Order the sample from Graz".into())]
}

/// A new device, where nothing has come yet.
fn coming(s: &mut App) {
    first(s);
    together(s);
    s.spaces.clear();
    s.welcome = false;
    s.sync.now = crate::sync::line::Now::Catching;
}

/// Rows of a plugin in a note. Table itself has no block, so here it gets one.
fn rows_note(s: &mut App) {
    if let Some(p) = s.plugs.of("table.sandstone") { p.about.block = "Rows".into() }
    s.doc = Doc::new(vec![Data::new(Kind::Title, "Everything for the towers"), Data::new(Kind::Text, "What is left, by date."), Data::new(Kind::Plug, "table.sandstone")]);
}

/// The page of an app, as it is once everything has been read.
fn page(s: &mut App, page: Page) {
    let look = s.prefs.clone();
    *s = work();
    s.set_prefs(|p, _| *p = look);
    s.add_app(Id::Table);
    s.add_app(Id::Canvas);
    s.welcome = false;
    s.apps.page = page;
    s.step(crate::phone::Stop::App(page));
    s.look_again();
    s.saver.settle(std::time::Duration::from_secs(5));
}

/// One of the sample canvases, as it is once its page is drawn.
fn canvas(s: &mut App, id: u64, f: impl FnOnce(&mut App)) {
    page(s, Page::One(Id::Canvas));
    s.show_canvas(id);
    f(s);
}

/// Canvases in the folders they are about, and one that is in none.
fn many_inside(s: &mut App) {
    in_folders(s);
    for name in ["Invoices", "Contracts", "Site visits", "Photos from the roof", "Suppliers", "Planning office", "Competition entries that we never sent", "Press", "Old drawings", "People"] {
        s.add_folder(name, Some(1));
    }
    let ids: Vec<u64> = s.notes.iter().filter(|h| h.trashed.is_none() && h.folder == Some(2)).map(|h| h.id).skip(2).take(4).collect();
    for id in ids { s.place(id, |h| h.folder = Some(1)); }
    s.relist();
    s.go(Scope::Folder(1));
}

fn in_folders(s: &mut App) {
    s.add_canvas("Kitchen ideas", None, None);
    s.add_canvas("Stairs and lift", None, Some(2));
    s.rename_canvas(900, "Facade and ground floor");
    s.put_canvas_at(&[900], Some(2));
    s.put_canvas_at(&[901], Some(3));
    s.relist();
}

/// The same after something was done on it: a command, or one thing chosen.
fn canvas_does(s: &mut App, id: u64, does: &str) {
    canvas(s, id, |s| {
        let (p, menu) = (plug::of_app(Id::Canvas).unwrap_or_default(), |m: &str| Menu::PlugMenu { of: plug::num("canvas.sandstone"), place: None, menu: m.into(), at: At::Key(format!("plug-canvas.sandstone-page:{m}")) });
        match does.split_once(' ') {
            Some(("choose", id)) => plug::tell_all(s, p, None, "chosen", vec![("list".into(), rune_json::Value::from(vec![rune_json::Value::from(id)]))], 0.0),
            Some(("menu", m)) => s.menu = Some(menu(m)),
            _ => plug::command(s, plug::num(p), does, &mut Tx::default()),
        }
    });
}

/// A new card that somebody is writing the name of, in the second column.
fn adds(s: &mut App, words: &str) {
    page(s, Page::One(Id::Kanban));
    s.show_folder(Id::Kanban, Some(2));
    crate::apps::lanes::pretend(s, Some(2), 1, words);
}

/// Pictures on the first canvas, with arrows and a card about them, and the first one chosen. One of them isn't on this device.
fn photos(s: &mut App) {
    canvas(s, 900, |_| {});
    use crate::apps::canvas::{Hue, Thing, What};
    for (file, name) in [(77, "harbour"), (78, "stockholm"), (79, "coffee")] { s.saver.write(Write::File(file, photo(name).into())) }
    let picture = |x, y, w, h, file, name: &str| What::Picture { at: [x, y], size: [w, h], file, name: name.into() };
    let all = [
        What::Area { at: [40.0, 40.0], size: [940.0, 520.0], name: "Entrance".into(), hue: Hue::Blue },
        picture(70.0, 90.0, 440.0, 244.0, 77, "Harbour.jpg"),
        picture(690.0, 90.0, 260.0, 137.0, 78, "Front.jpg"),
        picture(1040.0, 90.0, 240.0, 160.0, 1, "Yard.jpg"),
        picture(1040.0, 300.0, 240.0, 127.0, 79, "Bakery.jpg"),
        What::Card { at: [710.0, 330.0], wide: 220.0, tall: None, words: "The same bronze as the frames on the left".into(), hue: Hue::Yellow },
        What::Arrow { from: 41, to: 42, words: "same frame".into(), dash: false, both: false },
        What::Arrow { from: 42, to: 45, words: String::new(), dash: false, both: false },
    ].into_iter().enumerate().map(|(i, what)| Thing { id: 40 + i as u64, pos: i as f64, what }).collect::<Vec<_>>();
    s.saver.settle(std::time::Duration::from_secs(5));
    let was = s.saver.hand().things(900).expect("the canvas of the building");
    crate::apps::canvas::from_agent(s, 900, &was, &all);
    plug::tell_all(s, plug::of_app(Id::Canvas).unwrap_or_default(), None, "chosen", vec![("list".into(), rune_json::Value::from(vec![rune_json::Value::from("29")]))], 0.0);
}

/// Things that somebody made larger and smaller, on the first canvas instead of what is there, with one of them chosen.
fn sized(s: &mut App, one: &str) {
    canvas(s, 900, |_| {});
    use crate::apps::canvas::{Hue, Thing, What};
    let shape = |x, y, key: &str, name: &str, sub: &str, room| What::Shape { at: [x, y], key: key.into(), name: name.into(), sub: sub.into(), room };
    let all = [
        shape(60.0, 60.0, "bun", "Bun", "", Some([336.0, 190.0])),
        What::Card { at: [480.0, 60.0], wide: 336.0, tall: Some(190.0), words: "Emit the result\nSave the suggestions and post the event. It is pinned to the message that ended the interview.".into(), hue: Hue::Violet },
        shape(60.0, 330.0, "icon-rocket", "Launch", "On Thursday", None),
        shape(320.0, 330.0, "logo-notion", "Notion", "", Some([110.0, 48.0])),
        shape(480.0, 330.0, "icon-coffee", "A longer name that needs more than one line", "And a line under it", Some([200.0, 220.0])),
        What::Note { at: [720.0, 330.0], note: 100, room: Some([200.0, 280.0]) },
        What::Note { at: [60.0, 440.0], note: 101, room: Some([360.0, 90.0]) },
        What::Arrow { from: 40, to: 41, words: String::new(), dash: false, both: false },
    ].into_iter().enumerate().map(|(i, what)| Thing { id: 40 + i as u64, pos: i as f64, what }).collect::<Vec<_>>();
    s.saver.settle(std::time::Duration::from_secs(5));
    let was = s.saver.hand().things(900).expect("the canvas of the building");
    crate::apps::canvas::from_agent(s, 900, &was, &all);
    plug::tell_all(s, plug::of_app(Id::Canvas).unwrap_or_default(), None, "chosen", vec![("list".into(), rune_json::Value::from(vec![rune_json::Value::from(one)]))], 0.0);
}

/// Canvases that were asked for.
fn came(s: &mut App) {
    s.saver.settle(std::time::Duration::from_secs(5));
    while let Ok(a) = s.saver.answers.try_recv() {
        if let crate::store::Answer::Things(id, all) = a {
            crate::apps::canvas::came(s, id, all);
        }
    }
}

fn tower(s: &App) -> Option<u64> {
    s.folders.iter().find(|f| f.name == named("Harbour Tower")).map(|f| f.id)
}

/// A picture for the page on the web: a morning in November, in the theme `SANDSTONE_LOOK`.
fn show(s: &mut App, at: Page, f: impl FnOnce(&mut App)) {
    when::pretend(1_794_477_300 - crate::apps::calendar::outside::here(1_794_477_300));
    let look = std::env::var("SANDSTONE_LOOK").unwrap_or_else(|_| "white".into());
    page(s, at);
    s.set_prefs(|p, _| {
        p.choose(&look, false);
        p.mode = if p.is_dark(false) { Mode::Dark } else { Mode::Light };
    });
    given(s);
    if at == Page::Notes {
        reads(s);
        pictured(s, "harbour", Width::Page, "South corner, 14 October");
    } else {
        // Its words are only in the note that is open. On the other pages they would be saved beside those that are there.
        let doc = std::mem::replace(&mut s.doc, Doc::new(brief()));
        pictured(s, "harbour", Width::Page, "South corner, 14 October");
        s.doc = doc;
    }
    f(s);
}

/// The note for a talk, with a sentence selected.
fn talk(s: &mut App) {
    let Some(head) = s.notes.iter_mut().find(|h| h.title == "Talk at the school") else { return };
    head.date = None;
    head.tags.truncate(1);
    let head = head.clone();
    s.open_note(head.id);
    // What is written below is shown instead of what is saved.
    s.loading = None;
    s.open = Some(head);
    let p = |s: &str| Data::new(Kind::Text, s);
    let n = |s: &str| Data::new(Kind::Number(0), s);
    s.doc = Doc::new(vec![Data::new(Kind::Title, "Talk at the school"),
        p("25 minutes plus questions, about 60 second-year students. Show the mistakes. They see enough finished buildings."),
        Data::new(Kind::Quote, "Can you make it look less like a building?"), p("Real client comment from 2019. Open with it."),
        Data::new(Kind::Heading, "Order"), n("The school roof that leaked, and why"), n("Harbour Tower, only the stair"), n("What a week actually looks like. Mostly email.")]);
    let b = &s.doc.blocks()[1];
    let (id, at) = (b.id, b.edit.text.find("Show the").unwrap_or(0));
    s.doc.select(Sel { anchor: Pos { id, at }, head: Pos { id, at: at + 18 } }, false);
    s.hang_stale = true;
}

/// The library of a phone.
fn library(s: &mut App) {
    s.close_note();
    s.trail = Default::default();
}

/// A copy that is counted. The address leads nowhere.
fn counts(s: &mut App, said: &str) {
    s.count = crate::count::read(Some(if said == "yes" { "yes 2" } else { said }.into()), None, None);
    crate::count::begin(s, Some("http://127.0.0.1:9/count".into()), false);
    s.count.never();
}

pub const SCENES: &[Scene] = &[
    ("show-hero", |s| show(s, Page::Notes, |_| {})),
    ("show-write", |s| show(s, Page::Notes, talk)),
    ("show-spaces", |s| show(s, Page::Notes, library)),
    ("show-kanban", |s| show(s, Page::One(Id::Kanban), |s| { let f = tower(s); s.show_folder(Id::Kanban, f) })),
    ("show-calendar", |s| show(s, Page::One(Id::Calendar), others_calendars)),
    ("show-tasks", |s| show(s, Page::One(Id::Tasks), |s| plug::tell(s, "tasks.sandstone", None, "press", &[("what", "done")], 0.0))),
    ("show-table", |s| show(s, Page::One(Id::Table), |s| { let f = tower(s); s.show_folder(Id::Table, f) })),
    ("show-canvas", |s| show(s, Page::One(Id::Canvas), |s| s.show_canvas(900))),
    ("show-canvas-phone", |s| show(s, Page::One(Id::Canvas), |s| {
        let c = s.apps.canvas.all.iter().find(|c| c.id == 900).cloned().expect("the sample canvas");
        s.put_canvas(c, drawn([-720.0, 490.0]));
        s.show_canvas(900)
    })),
    ("light-library", |s| { light(s); library(s) }),
    ("light-count", |s| { light(s); counts(s, "") }),
    ("dark-count", |s| { dark(s); counts(s, "") }),
    ("light-count-library", |s| { light(s); library(s); counts(s, "") }),
    ("dark-count-library", |s| { dark(s); library(s); counts(s, "") }),
    ("light-count-what", |s| { light(s); counts(s, "yes"); s.over = Some(Over::Count) }),
    ("dark-count-what", |s| { dark(s); counts(s, "yes"); s.count.kept = crate::count::sample(); s.over = Some(Over::Count) }),
    ("light-count-off", |s| { light(s); counts(s, "no"); s.over = Some(Over::Count) }),
    ("light-count-own", |s| { light(s); s.over = Some(Over::Count) }),
    ("light-tell", |s| { light(s); crate::tell::sample(s, false, "", "ana@example.com", None) }),
    ("dark-tell", |s| { dark(s); crate::tell::sample(s, true, "Let me colour the columns of a board, so that I see from afar what is late", "", None) }),
    ("light-tell-full", |s| { light(s); crate::tell::sample(s, false, &"I drag a card to Done and it jumps back to where it was. It happens on the board of Harbour Tower, and only with the third card. ".repeat(6), "somebody.with.a.long.name@an-office-with-a-long-name.example.com", crate::tell::pretend()); s.tell.wrong = Some("This is too long. The limit is 5,000 characters".into()) }),
    ("dark-library", |s| { dark(s); library(s) }),
    ("light-library-spaces", |s| { studio(s); library(s) }),
    ("light-library-people", |s| { light(s); news(s, 4); library(s) }),
    ("light-library-apps", |s| { light(s); page(s, Page::Apps); s.apps.page = Page::Notes; library(s) }),
    ("light-list", |s| { light(s); s.go(Scope::All) }),
    ("dark-list", |s| { dark(s); s.go(Scope::All) }),
    ("light-list-menu", |s| { light(s); s.go(Scope::All); s.menu = Some(Menu::Note { id: 2, at: At::Key("n2".into()) }) }),
    ("light-people", |s| { light(s); together(s); }),
    ("light-synced", |s| { light(s); together(s); s.menu = Some(Menu::Sync { at: At::Key("sync-state".into()) }) }),
    ("dark-offline", |s| { dark(s); together(s); (s.sync.now, s.sync.away) = (Now::Offline, true); s.menu = Some(Menu::Sync { at: At::Key("sync-state".into()) }) }),
    ("dark-free", |s| { dark(s); together(s); free(s); s.menu = Some(Menu::Sync { at: At::Key("sync-state".into()) }) }),
    ("light-free", |s| { light(s); together(s); free(s); s.menu = Some(Menu::Sync { at: At::Key("sync-state".into()) }) }),
    ("light-plus-ended", |s| { light(s); together(s); free(s); s.sync.me.as_mut().unwrap().until = 1; s.menu = Some(Menu::Sync { at: At::Key("sync-state".into()) }) }),
    ("light-old", |s| { light(s); together(s); s.sync.trouble = Some(Trouble::Old); s.menu = Some(Menu::Sync { at: At::Key("sync-state".into()) }) }),
    ("light-full", |s| { light(s); together(s); s.sync.trouble = Some(Trouble::Full); s.sync.me.as_mut().unwrap().bytes = 9_990_000_000; s.menu = Some(Menu::Sync { at: At::Key("sync-state".into()) }) }),
    ("light-saved", |s| { light(s); s.sync.place = Some("x".into()); s.menu = Some(Menu::Sync { at: At::Key("sync-state".into()) }) }),
    ("light-sign-in", |s| { light(s); s.sync.place = Some("x".into()); account(s, Step::Email, "") }),
    ("dark-code", |s| { dark(s); s.sync.place = Some("x".into()); account(s, Step::Code, "4821"); if let Some(Over::Account(a)) = &mut s.over { a.edit.anchor = 4 } }),
    ("light-code-wrong", |s| { light(s); s.sync.place = Some("x".into()); account(s, Step::Code, "482113"); wrong(s, "That code isn\u{2019}t right") }),
    ("light-name", |s| { light(s); together(s); account(s, Step::Name, "Ana") }),
    ("light-account", |s| { light(s); together(s); account(s, Step::Home, "") }),
    ("dark-account", |s| { dark(s); together(s); account(s, Step::Home, "") }),
    ("light-plus", |s| { light(s); together(s); s.sync.me.as_mut().unwrap().plus = false; account(s, Step::Home, "") }),
    ("dark-new-here", |s| { dark(s); first(s); s.sync.place = Some("x".into()); together(s); s.spaces.clear(); let me = s.sync.me.as_mut().unwrap(); (me.plus, me.invites, me.spaces) = (false, Vec::new(), Vec::new()); account(s, Step::Home, ""); s.sync.devices.truncate(1) }),
    ("dark-new-free", |s| { dark(s); first(s); s.sync.place = Some("x".into()); together(s); s.spaces.clear(); let me = s.sync.me.as_mut().unwrap(); (me.plus, me.invites, me.spaces) = (false, Vec::new(), Vec::new()) }),
    ("light-paying", |s| { light(s); together(s); s.sync.me.as_mut().unwrap().plus = false; account(s, Step::Home, ""); if let Some(Over::Account(a)) = &mut s.over { a.paying = true } }),
    ("light-let-in", |s| { use crate::safe::Step; light(s); dark_here(s); safe(s, Step::Door, "") }),
    ("dark-let-in-asked", |s| { use crate::safe::Step; dark(s); dark_here(s); s.sync.me.as_mut().unwrap().doors[0].help = true; safe(s, Step::Door, "") }),
    ("light-let-in-same", |s| { use crate::safe::Step; light(s); dark_here(s); s.sync.held.handed = true; safe(s, Step::Door, "") }),
    ("light-recovery-type", |s| { use crate::safe::Step; light(s); dark_here(s); safe(s, Step::Typed, "YPRK-2TBG-ANS9-JAF7-QGBD-5SKB-CJ0A"); if let Some(Over::Safe(w)) = &mut s.over { w.wrong = Some("4 characters are missing".into()) } }),
    ("dark-start-again", |s| { use crate::safe::Step; dark(s); dark_here(s); safe(s, Step::Again, "") }),
    ("light-recovery-key", |s| { use crate::safe::Step; light(s); keyed(s); paper(s); safe(s, Step::Paper, "") }),
    ("dark-recovery-key", |s| { use crate::safe::Step; dark(s); keyed(s); paper(s); safe(s, Step::Paper, "") }),
    ("light-leaving-key", |s| { use crate::safe::Step; light(s); keyed(s); paper(s); safe(s, Step::Paper, ""); if let Some(Over::Safe(w)) = &mut s.over { (w.leaving, w.sure) = (true, true) } }),
    ("dark-leaving-key", |s| { use crate::safe::Step; dark(s); keyed(s); paper(s); safe(s, Step::Paper, ""); if let Some(Over::Safe(w)) = &mut s.over { (w.leaving, w.sure) = (true, true) } }),
    ("light-trust", |s| { use crate::safe::Step; light(s); keyed(s); safe(s, Step::Who, "") }),
    ("light-trust-same", |s| { use crate::safe::Step; light(s); keyed(s); safe(s, Step::Same { email: "vesna@example.com".into(), public: some_key(2) }, "") }),
    ("light-locked", |s| { light(s); dark_here(s) }),
    ("light-locked-empty", |s| { light(s); dark_here(s); s.notes.clear(); s.open = None; s.relist() }),
    ("light-locked-first", |s| { light(s); first(s); dark_here(s); s.spaces.clear(); s.sync.me.as_mut().unwrap().spaces.clear() }),
    ("dark-keep-key", |s| { dark(s); keyed(s); paper(s) }),
    ("light-new-device", |s| { light(s); keyed(s).doors = vec![door("Pixel 10 Pro XL", false)] }),
    ("dark-asks-help", |s| { dark(s); keyed(s).asked = vec![door("Vesna", true)] }),
    ("light-new-keys", |s| { light(s); strange(s, false) }),
    ("dark-web-agent-in", |s| { dark(s); strange(s, true) }),
    ("light-web-agent-much", |s| { light(s); strange_with_much(s) }),
    ("dark-web-agent-much", |s| { dark(s); strange_with_much(s) }),
    ("light-account-safe", |s| { light(s); helped(s); account(s, Step::Home, "") }),
    ("light-emails", |s| { light(s); addressed(s, Role::Owner, bill(0, false)); account(s, Step::Home, "") }),
    ("dark-emails-open", |s| { dark(s); addressed(s, Role::Member, None); account(s, Step::Home, ""); let e = s.me().unwrap().emails[2].clone(); if let Some(Over::Account(a)) = &mut s.over { a.open = Some(e) } }),
    ("light-emails-covered", |s| { light(s); addressed(s, Role::Member, None); let me = s.sync.me.as_mut().unwrap(); (me.plus, me.emails) = (false, vec!["ana@studio.example".into()]); me.email = "ana@studio.example".into(); account(s, Step::Home, "") }),
    ("light-email-add", |s| { light(s); addressed(s, Role::Owner, None); account(s, Step::Email, "ana@"); if let Some(Over::Account(a)) = &mut s.over { a.more = true } }),
    ("dark-email-taken", |s| { dark(s); addressed(s, Role::Owner, None); account(s, Step::Code, "482113"); if let Some(Over::Account(a)) = &mut s.over { (a.more, a.email) = (true, "ana@studio.example".into()) } wrong(s, "This address has its own Sandstone account. Sign in with it, move what you need, and delete that account. Then you can add it here") }),
    ("light-space-each-pays", |s| { light(s); let id = addressed(s, Role::Owner, None); people(s, id) }),
    ("dark-space-one-pays", |s| { dark(s); let id = addressed(s, Role::Owner, bill(0, false)); people(s, id) }),
    ("light-space-bill-ends", |s| { light(s); let id = addressed(s, Role::Owner, bill(1, false)); people(s, id) }),
    ("light-space-refused", |s| { light(s); let id = addressed(s, Role::Owner, bill(0, false)); refused(s, id); people(s, id) }),
    ("dark-bill-refused", |s| { dark(s); let id = addressed(s, Role::Owner, bill(0, false)); refused(s, id); account(s, Step::Home, "") }),
    ("light-space-bill-other", |s| { light(s); let id = addressed(s, Role::Owner, bill(1, true)); people(s, id) }),
    ("light-space-paying", |s| { light(s); let id = addressed(s, Role::Owner, None); people(s, id); if let Some(Over::People(x)) = &mut s.over { x.paying = true } }),
    ("dark-space-paid-for", |s| { dark(s); let id = addressed(s, Role::Member, None); s.sync.me.as_mut().unwrap().plus = false; people(s, id) }),
    ("light-invited-paid", |s| { light(s); addressed(s, Role::Owner, None); invited(s); for v in &mut s.sync.me.as_mut().unwrap().invites { (v.to, v.paid) = ("ana.k@a-rather-long-name-of-a-company.example".into(), true) } }),
    ("light-delete", |s| { light(s); together(s); account(s, Step::Delete, "") }),
    ("light-share", |s| { light(s); together(s); share(s, What::Note(1), "") }),
    ("dark-share", |s| { dark(s); together(s); share(s, What::Folder(3), "") }),
    ("light-share-find", |s| { light(s); together(s); share(s, What::Folder(3), "lu") }),
    ("light-share-choices", |s| { light(s); together(s); let f = s.folders.iter().find(|f| f.space.is_some()).map_or(3, |f| f.id); share(s, What::Folder(f), ""); if let Some(Menu::Share { x, .. }) = &mut s.menu { x.open = Some(6) } }),
    ("light-share-out", |s| { light(s); s.sync.place = Some("x".into()); share(s, What::Note(1), "") }),
    ("light-beside", |s| { light(s); beside(s) }),
    ("dark-beside", |s| { dark(s); beside(s) }),
    ("dark-own-device", |s| { dark(s); together(s); let me = s.me().map_or(0, |m| m.id); crate::beside::pretend(s, me, Some((1, 48, 48)), Vec::new()); }),
    ("light-beside-canvas", |s| { light(s); canvas(s, 900, |s| { together(s); crate::beside::pretend(s, 2, None, vec![5]); crate::beside::pretend(s, 3, None, vec![2]) }) }),
    ("light-board-people", |s| { light(s); page(s, Page::One(Id::Kanban)); given(s) }),
    ("dark-board-people", |s| { dark(s); page(s, Page::One(Id::Kanban)); given(s); plug::tell(s, "kanban.sandstone", None, "press", &[("what", "only 3")], 0.0) }),
    ("light-people-menu", |s| { light(s); together(s); s.give(1, 2, true); s.give(1, 3, true); s.menu = Some(Menu::People { id: 1, at: At::Key("people".into()) }) }),
    ("light-person", |s| { light(s); together(s); s.give(1, 3, true); s.menu = Some(Menu::Add { id: 1, at: At::Key("add-detail".into()), edit: crate::ui::typing("") }) }),
    ("light-news", |s| { light(s); news(s, 4); s.menu = Some(Menu::News { at: At::Key("news".into()), was: when::now() - 20_000 }) }),
    ("dark-news", |s| { dark(s); news(s, 4); s.menu = Some(Menu::News { at: At::Key("news".into()), was: when::now() - 6_000 }) }),
    ("light-news-none", |s| { light(s); together(s); s.sync.comments.clear(); s.menu = Some(Menu::News { at: At::Key("news".into()), was: 0 }) }),
    ("light-news-note", |s| { light(s); news(s, 3) }),
    ("light-public-off", |s| { light(s); together(s); share(s, What::Note(1), "") }),
    ("light-public", |s| { light(s); together(s); public(s); share(s, What::Note(1), "") }),
    ("dark-public", |s| { dark(s); together(s); public(s); share(s, What::Note(1), "") }),
    ("light-remark", |s| { light(s); remarks(s); crate::remarks::go(s, 70, &mut Tx::default()) }),
    ("dark-remark", |s| { dark(s); remarks(s); crate::remarks::go(s, 70, &mut Tx::default()) }),
    ("light-remark-new", |s| { light(s); remarks(s); chosen(s); crate::remarks::start(s, &mut Tx::default()); }),
    ("light-remark-bar", |s| { light(s); remarks(s); chosen(s) }),
    ("light-remark-guest", |s| { light(s); guest(s, Level::Comment); remarks(s); chosen(s) }),
    ("light-remarks", |s| { light(s); remarks(s); s.menu = Some(Menu::Remarks { at: At::Key("remarks-open".into()) }) }),
    ("light-remark-all", |s| { light(s); page(s, Page::One(Id::Kanban)); together(s); s.sync.comments.clear(); s.look_into(1, &mut Tx::default()); remark(s, 75, 1, 2, 90, None, &[], "Can this go to the city on Friday?"); remark(s, 76, 1, 3, 40, Some(75), &[], "Yes, once the last two are done."); crate::remarks::show(s, 75, &mut Tx::default()) }),
    ("dark-remark-list", |s| { dark(s); remarks(s); remark(s, 75, 1, 2, 90, None, &[], "Can this go to the city on Friday?"); s.menu = Some(Menu::Remarks { at: At::Key("remarks-open".into()) }) }),
    ("light-remark-canvas", |s| { light(s); canvas(s, 900, |s| {
        together(s);
        remark(s, 80, 900, 3, 40, None, &[("thing", "5"), ("words", "The darker bronze")], "The sample outside looks lighter. Can we see it wet?");
        crate::remarks::show(s, 80, &mut Tx::default());
    }) }),
    ("light-guest", |s| { light(s); guest(s, Level::Comment); share(s, What::Note(1), "") }),
    ("light-invited", |s| { light(s); together(s); invited(s) }),
    ("dark-invited", |s| { dark(s); together(s); invited(s) }),
    ("light-space-people", |s| { light(s); let id = together(s); people(s, id) }),
    ("light-private", |s| { light(s); let (_, x) = hidden(s); let f = s.private_folder(x).unwrap().id; s.go(Scope::Folder(f)) }),
    ("dark-private", |s| { dark(s); let (_, x) = hidden(s); let f = s.private_folder(x).unwrap().id; folder_menu(s, f) }),
    ("light-private-library", |s| { light(s); hidden(s); library(s) }),
    ("light-private-hide", |s| { light(s); let (id, _) = hidden(s); let f = s.folders.iter().find(|f| f.space == Some(id) && f.parent.is_none()).unwrap().id; folder_menu(s, f) }),
    ("light-private-open", |s| { light(s); let (_, x) = hidden(s); let f = s.private_folder(x).unwrap().id; s.menu = Some(Menu::Unhide { folder: f, at: At::Key(format!("folder{f:x}")) }) }),
    ("light-private-new", |s| { light(s); let (id, _) = hidden(s); crate::popup::name(s, crate::popup::Naming::NewPrivate(id), At::Key("space".into()), &mut Tx::default()) }),
    ("light-private-people", |s| { light(s); let (_, x) = hidden(s); s.over = Some(Over::People(Box::new(Share::of(What::Space(x))))) }),
    ("dark-private-people", |s| { dark(s); let (_, x) = hidden(s); let mut w = Share::of(What::Space(x)); w.open = Some(3); s.over = Some(Over::People(Box::new(w))) }),
    ("light-private-member", |s| { light(s); let (_, x) = as_member(s, Level::Edit); s.over = Some(Over::People(Box::new(Share::of(What::Space(x))))) }),
    ("light-space-owner", |s| { light(s); let (id, _) = hidden(s); people(s, id); if let Some(Over::People(x)) = &mut s.over { x.open = Some(4) } }),
    ("light-space-member", |s| { light(s); let (id, _) = as_member(s, Level::Edit); people(s, id) }),
    ("dark-space-reader", |s| { dark(s); let (id, _) = as_member(s, Level::Read); people(s, id) }),
    ("light-private-share", |s| { light(s); let (_, x) = hidden(s); let n = s.notes.iter().find(|h| h.space == Some(x)).unwrap().id; share(s, What::Note(n), "") }),
    ("light-reader-share", |s| { light(s); let (id, _) = as_member(s, Level::Read); let n = s.notes.iter().find(|h| h.space == Some(id)).unwrap().id; share(s, What::Note(n), "") }),
    ("light-space-letters", |s| { light(s); lettered(s) }),
    ("light-safe-code", |s| { light(s); lettered(s); s.over = Some(Over::Safe(Box::new(crate::safe::Safe { step: crate::safe::Step::Code { public: some_key(6), of: Some(("Vesna".into(), 1)) }, ..Default::default() }))) }),
    ("dark-safe-code", |s| { dark(s); lettered(s); s.over = Some(Over::Safe(Box::new(crate::safe::Safe { step: crate::safe::Step::Code { public: some_key(6), of: None }, ..Default::default() }))) }),
    ("dark-space-letters", |s| { dark(s); lettered(s) }),
    ("dark-space-people", |s| { dark(s); let id = together(s); people(s, id); if let Some(Over::People(x)) = &mut s.over { x.open = Some(3) } }),
    ("light-agents", |s| { light(s); agents(s, Tab2::Who) }),
    ("dark-agents", |s| { dark(s); agents(s, Tab2::Who) }),
    ("light-agents-none", |s| { light(s); agents(s, Tab2::Who); s.agents.all.clear() }),
    ("dark-agents-paused", |s| { dark(s); agents(s, Tab2::Who); s.agents.paused = true }),
    ("light-agents-acts", |s| { light(s); agents(s, Tab2::Acts) }),
    ("light-agents-log", |s| { light(s); agents(s, Tab2::Log) }),
    ("dark-agents-log", |s| { dark(s); agents(s, Tab2::Log) }),
    ("light-agents-connect", |s| { light(s); agents(s, Tab2::Who); s.over = Some(Over::Connect("cursor".into(), None)) }),
    ("dark-agents-connect", |s| { dark(s); agents(s, Tab2::Who); s.over = Some(Over::Connect("openai".into(), None)) }),
    ("light-agents-other", |s| { light(s); agents(s, Tab2::Who); s.over = Some(Over::Connect("mcp".into(), None)) }),
    ("light-agents-wrong", |s| { light(s); agents(s, Tab2::Who); s.over = Some(Over::Connect("copilot".into(), Some("~/.copilot/mcp-config.json isn\u{2019}t written as expected, so nothing was changed there".into()))) }),
    ("light-agents-far", |s| { light(s); afar(s) }),
    ("light-agents-far-but", |s| { light(s); afar_but(s) }),
    ("dark-agents-far-but", |s| { dark(s); afar_but(s) }),
    ("dark-agents-far", |s| { dark(s); afar(s) }),
    ("light-agents-far-log", |s| { light(s); afar(s); s.agents.tab = Tab2::Log }),
    ("light-agents-far-menu", |s| { light(s); afar(s); s.menu = Some(Menu::Agent { who: "@41".into(), at: At::Key("agent-@41".into()) }) }),
    ("light-key", |s| { light(s); afar(s); s.over = Some(Over::Key(Box::new(crate::agents::key::Key::at(crate::agents::key::Step::Name)))) }),
    ("dark-key-made", |s| { dark(s); afar(s); made(s) }),
    ("light-key-made", |s| { light(s); afar(s); made(s) }),
    ("light-key-web", |s| { light(s); afar(s); s.over = Some(Over::Key(Box::new(crate::agents::key::Key::at(crate::agents::key::Step::Web)))) }),
    ("light-agents-far-only", |s| { light(s); afar(s); s.agents.all.clear() }),
    ("light-key-plus", |s| { light(s); agents(s, Tab2::Who); s.sync.place = Some("https://example.com".into()); s.over = Some(Over::Key(Box::new(crate::agents::key::Key::at(crate::agents::key::Step::Name)))) }),
    ("light-ask-far", |s| { light(s); afar(s); s.apps.page = Page::Notes; s.look_again(); asks(s, "notes_write", "change Window supplier", "You asked me to write down what the two suppliers said.", words_changed()); if let Some(a) = s.agents.asks.last_mut() { (a.who, a.answer) = ("@42".into(), crate::agents::To::There(1)) } }),
    ("light-agents-menu", |s| { light(s); agents(s, Tab2::Who); s.menu = Some(Menu::Agent { who: "claude".into(), at: At::Key("agent-claude".into()) }) }),
    ("light-agents-folder", |s| { light(s); agents(s, Tab2::Who); s.menu = Some(Menu::AgentFolder { who: "claude".into(), space: None, at: At::Key("apart-claude-me".into()) }) }),
    ("light-ask", |s| { light(s); agents(s, Tab2::Who); s.apps.page = Page::One(Id::Kanban); s.look_again(); asks(s, "kanban_move", "move 3 cards to Review", "All three have a note from you that says they are ready to look at.", cards()) }),
    ("dark-ask", |s| { dark(s); agents(s, Tab2::Who); s.apps.page = Page::Notes; s.look_again(); asks(s, "notes_write", "change Window supplier", "You asked me to write down what the two suppliers said.", words_changed()); asks(s, "notes_pin", "", "", Vec::new()) }),
    ("light-agents-busy", |s| { light(s); agents(s, Tab2::Who); s.apps.page = Page::Notes; s.look_again(); s.agents.busy = Some(crate::agents::busy("claude", true)) }),
    ("light-apps", |s| { light(s); page(s, Page::Apps) }),
    ("dark-apps", |s| { dark(s); page(s, Page::Apps); s.lose_app(Id::Kanban); s.lose_app(Id::Table) }),
    ("light-offer", |s| { light(s); page(s, Page::Apps); s.lose_app(Id::Table); s.over = Some(Over::Offer(Id::Table)) }),
    ("dark-offer", |s| { dark(s); page(s, Page::Apps); s.lose_app(Id::Kanban); s.over = Some(Over::Offer(Id::Kanban)) }),
    ("light-board-cards", |s| { light(s); page(s, Page::One(Id::Kanban)); full_cards(s) }),
    ("light-board-tags", |s| { light(s); page(s, Page::One(Id::Kanban)); full_cards(s); s.menu = Some(Menu::PlugMenu { of: plug::num("kanban.sandstone"), place: None, menu: "tags".into(), at: At::Key("plug-kanban.sandstone-page:tags".into()) }) }),
    ("light-board-tag", |s| { light(s); page(s, Page::One(Id::Kanban)); full_cards(s); plug::tell(s, "kanban.sandstone", None, "press", &[("what", "tag client")], 0.0) }),
    ("dark-board-cards", |s| { dark(s); page(s, Page::One(Id::Kanban)); full_cards(s); s.show_folder(Id::Kanban, Some(2)) }),
    ("light-kanban", |s| { light(s); page(s, Page::One(Id::Kanban)); s.show_folder(Id::Kanban, Some(2)) }),
    ("dark-kanban", |s| { dark(s); page(s, Page::One(Id::Kanban)); s.show_folder(Id::Kanban, Some(3)) }),
    ("light-folder-inside", |s| { light(s); page(s, Page::Notes); s.go(Scope::Folder(1)) }),
    ("dark-folder-inside", |s| { dark(s); page(s, Page::Notes); s.go(Scope::Folder(1)) }),
    ("light-folder-many", |s| { light(s); page(s, Page::Notes); many_inside(s) }),
    ("dark-folder-many", |s| { dark(s); page(s, Page::Notes); many_inside(s) }),
    ("light-folder-drawn", |s| { light(s); page(s, Page::Notes); in_folders(s); s.go(Scope::Folder(2)) }),
    ("dark-folder-drawn", |s| { light(s); dark(s); page(s, Page::Notes); in_folders(s); s.go(Scope::Folder(2)) }),
    ("light-folder-drawn-inside", |s| { light(s); page(s, Page::Notes); in_folders(s); s.go(Scope::Folder(1)) }),
    ("light-drawn-menu", |s| { light(s); page(s, Page::Notes); in_folders(s); s.go(Scope::Folder(2)); s.menu = Some(Menu::Canvas { id: 900, at: At::Key("drawn384".into()) }) }),
    ("light-drawn-move", |s| { light(s); page(s, Page::Notes); in_folders(s); s.go(Scope::Folder(2)); s.menu = Some(Menu::Move { id: 900, at: At::Key("drawn384".into()), edit: rune::TextEdit::new(""), pick: 2 }) }),
    ("light-drawn-new", |s| { light(s); page(s, Page::Notes); s.go(Scope::Folder(2)); s.menu = Some(Menu::Name { what: crate::popup::Naming::NewCanvas { space: None, folder: Some(2) }, at: At::Key("folder-menu".into()), edit: rune::TextEdit::new("") }) }),
    ("light-canvas-folders", |s| { light(s); canvas_does(s, 900, "menu canvases"); in_folders(s) }),
    ("light-project-drawn", |s| { light(s); updates(s); s.add_app(Id::Canvas); let id = wedding(s); s.add_canvas("Tables in the barn", None, Some(id)); s.add_canvas("Garden plan", None, Some(id)); s.look_in(Scope::Folder(id)); s.visit(Page::Project(id), &mut Tx::default()) }),
    ("light-folder-views", |s| { light(s); s.go(Scope::Folder(2)) }),
    ("light-folder-calendar", |s| { light(s); s.go(Scope::Folder(2)); crate::apps::show_in(s, Id::Calendar, 2, &mut Tx::default()) }),
    ("light-folder-week", |s| { light(s); s.go(Scope::Folder(2)); crate::apps::show_in(s, Id::Calendar, 2, &mut Tx::default()); plug::tell(s, "calendar.sandstone", None, "press", &[("what", "week")], 0.0) }),
    ("light-kanban-about", |s| { light(s); page(s, Page::One(Id::Kanban)); s.show_folder(Id::Kanban, Some(2)); s.menu = Some(Menu::About { app: Id::Kanban, at: At::Key("app-more".into()) }) }),
    ("light-peek-board", |s| { light(s); page(s, Page::One(Id::Kanban)); s.show_folder(Id::Kanban, Some(2)); s.look_into(1, &mut Tx::default()) }),
    ("dark-peek-board", |s| { dark(s); page(s, Page::One(Id::Kanban)); together(s); s.look_into(1, &mut Tx::default()) }),
    ("light-peek-calendar", |s| { light(s); page(s, Page::One(Id::Calendar)); s.look_into(104, &mut Tx::default()) }),
    ("dark-peek-calendar", |s| { dark(s); page(s, Page::One(Id::Calendar)); s.look_into(3, &mut Tx::default()) }),
    ("light-peek-tasks", |s| { light(s); page(s, Page::One(Id::Tasks)); together(s); s.look_into(2, &mut Tx::default()) }),
    ("light-peek-more", |s| { light(s); page(s, Page::One(Id::Table)); s.look_into(1, &mut Tx::default()); s.menu = Some(Menu::More { at: At::Key("more".into()) }) }),
    ("light-kanban-all", |s| { light(s); page(s, Page::One(Id::Kanban)) }),
    ("light-kanban-drop", |s| { light(s); page(s, Page::One(Id::Kanban)); s.show_folder(Id::Kanban, Some(2)); s.apps.drop = Some(Drop::Lane(2, Some(104))) }),
    ("light-kanban-column", |s| {
        light(s);
        page(s, Page::One(Id::Kanban));
        s.show_folder(Id::Kanban, Some(3));
        plug::tell(s, "kanban.sandstone", None, "command", &[("what", "change c2")], 0.0);
    }),
    ("light-kanban-which", |s| { light(s); page(s, Page::One(Id::Kanban)); s.menu = Some(Menu::Which { of: Page::One(Id::Kanban), at: At::Key("app-folder".into()) }) }),
    ("dark-app-menu", |s| { dark(s); page(s, Page::One(Id::Tasks)); s.menu = Some(Menu::About { app: Id::Tasks, at: At::Key("app-more".into()) }) }),
    ("light-calendar", |s| { light(s); page(s, Page::One(Id::Calendar)) }),
    ("dark-calendar", |s| { dark(s); page(s, Page::One(Id::Calendar)); plug::tell(s, "calendar.sandstone", None, "press", &[("what", "hide -/2")], 0.0) }),
    ("light-week", |s| { light(s); a_week(s) }),
    ("dark-week", |s| { dark(s); a_week(s); others_calendars(s) }),
    ("light-week-hour", |s| { light(s); a_week(s); let day = when::today(s.offset) + 1; s.menu = Some(Menu::Name { what: crate::popup::Naming::Event { day, whose: crate::apps::calendar::Whose::Plug(plug::num("calendar.sandstone"), None), hour: Some((13 * 60, 60)) }, at: At::Key("new-hours".into()), edit: crate::ui::typing("Lunch with Vesna") }) }),
    ("light-week-empty", |s| { light(s); s.apps.tasks = Default::default(); for h in &mut s.notes { h.date = None } page(s, Page::One(Id::Calendar)); plug::tell(s, "calendar.sandstone", None, "press", &[("what", "week")], 0.0) }),
    ("light-calendar-others", |s| { light(s); page(s, Page::One(Id::Calendar)); others_calendars(s) }),
    ("dark-calendar-others", |s| { dark(s); page(s, Page::One(Id::Calendar)); others_calendars(s) }),
    ("light-calendar-event", |s| {
        light(s);
        page(s, Page::One(Id::Calendar));
        others_calendars(s);
        let day = when::today(s.offset);
        let found = outside::on(s, day, day + 14).into_iter().find(|x| x.1.event(x.2).is_some_and(|e| e.title.starts_with("Site"))).map(|x| (x.0, x.1.kept.id, *x.2));
        if let Some((_, id, time)) = found { s.menu = Some(Menu::Event { id, time, at: At::Key("plug-calendar.sandstone-page:next".into()) }) }
    }),
    ("dark-calendar-trouble", |s| {
        dark(s);
        page(s, Page::One(Id::Calendar));
        others_calendars(s);
        s.apps.outside.all[1].trouble = Some("Nothing is at that link any more. Copy it again from your calendar".into());
        s.menu = Some(Menu::Outside { id: 72, at: At::Key("co48-more".into()) });
    }),
    ("light-calendar-add", |s| { light(s); page(s, Page::One(Id::Calendar)); s.over = Some(Over::Calendars(Box::new(Connect::new(Side::Here)))) }),
    ("dark-calendar-add-wrong", |s| {
        dark(s);
        page(s, Page::One(Id::Calendar));
        let mut c = Connect::new(Side::Here);
        (c.edit, c.from, c.wrong) = (rune::TextEdit::new("https://calendar.example.com/me"), From::Outlook, Some("That is a page and not a calendar. Copy the address that ends in .ics".into()));
        s.over = Some(Over::Calendars(Box::new(c)));
    }),
    ("light-calendar-ours", |s| {
        light(s);
        page(s, Page::One(Id::Calendar));
        afar(s);
        s.apps.page = Page::One(Id::Calendar);
        if let Some(m) = s.sync.me.as_mut() {
            m.links = vec![crate::sync::wire::Link { id: 1, space: None, url: "https://example.com/calendar/x.ics".into() }];
        }
        s.over = Some(Over::Calendars(Box::new(Connect::new(Side::There))));
    }),
    ("dark-calendar-ours-free", |s| { dark(s); page(s, Page::One(Id::Calendar)); s.over = Some(Over::Calendars(Box::new(Connect::new(Side::There)))) }),
    ("light-calendar-tasks", |s| { light(s); plans(s, false); s.visit(Page::One(Id::Calendar), &mut Tx::default()) }),
    ("dark-calendar-tasks", |s| { dark(s); plans(s, false); s.visit(Page::One(Id::Calendar), &mut Tx::default()) }),
    ("light-calendar-tasks-day", |s| {
        light(s);
        plans(s, false);
        s.visit(Page::One(Id::Calendar), &mut Tx::default());
        let day = when::today(s.offset);
        s.menu = Some(Menu::Day { day, whose: crate::apps::calendar::Whose::Plug(plug::num("calendar.sandstone"), None), at: At::Key(format!("day{day}")) });
    }),
    ("light-news-done", |s| {
        light(s);
        plans(s, false);
        s.visit(Page::Notes, &mut Tx::default());
        s.menu = Some(Menu::News { at: At::Key("news".into()), was: when::now() - 1_800 });
    }),
    ("light-calendar-day", |s| {
        light(s);
        page(s, Page::One(Id::Calendar));
        let day = when::today(s.offset) + 3;
        s.menu = Some(Menu::Day { day, whose: crate::apps::calendar::Whose::Plug(plug::num("calendar.sandstone"), None), at: At::Key(format!("more{day}")) });
    }),
    ("light-events", |s| { light(s); page(s, Page::One(Id::Calendar)); events(s) }),
    ("dark-events", |s| { dark(s); page(s, Page::One(Id::Calendar)); events(s) }),
    ("light-events-next", |s| {
        light(s);
        page(s, Page::One(Id::Calendar));
        events(s);
        let monday = when::today(s.offset) - when::weekday(when::today(s.offset)) as i64;
        for (i, (title, from, long)) in [("Kitchen fair in Milan with the whole team and the two of the suppliers", 9, 6), ("Paint the lobby", 10, 2), ("Marta is away", 11, 12), ("Audit", 12, 0)].into_iter().enumerate() {
            let head = Head { id: 1300 + i as u64, title: title.into(), created: when::now(), edited: when::now(), folder: [Some(2), Some(3), None, Some(4)][i], date: Some(when::Date { day: monday + from, minute: None }), times: crate::times::Times { long: long * 1440, ..Default::default() }, ..Head::default() };
            s.notes.insert(0, head.clone());
            s.saver.save(crate::store::Save { head, changes: crate::doc::Changes { written: vec![(Data::new(Kind::Title, title), 0.0)], removed: Vec::new() } });
        }
        s.relist();
        plug::tell(s, "calendar.sandstone", None, "press", &[("what", "next")], 0.0);
    }),
    ("light-event-peek", |s| { light(s); let d = when::today(s.offset); event_open(s, 1201, Some(d - when::weekday(d) as i64 + 15)) }),
    ("dark-event-peek", |s| { dark(s); event_open(s, 1202, None) }),
    ("light-event-date", |s| { light(s); let d = when::today(s.offset); event_open(s, 1201, Some(d - when::weekday(d) as i64 + 15)); let d = crate::details::dating(s, 1201); s.menu = Some(Menu::Date { id: 1201, at: At::Key("date".into()), d }) }),
    ("dark-event-date", |s| { dark(s); event_open(s, 1202, None); let d = crate::details::dating(s, 1202); s.menu = Some(Menu::Date { id: 1202, at: At::Key("date".into()), d }) }),
    ("light-event-repeat", |s| { light(s); event_open(s, 1201, None); crate::event::repeat(s, 1201, At::Key("date".into()), &mut Tx::default()) }),
    ("dark-event-bell", |s| { dark(s); event_open(s, 1201, None); s.menu = Some(Menu::Bell { id: 1201, at: At::Key("date".into()) }) }),
    ("light-event-move", |s| { light(s); page(s, Page::One(Id::Calendar)); events(s); let d = when::today(s.offset); let start = d - when::weekday(d) as i64 + 1; s.menu = Some(Menu::Times { id: 1201, start, wish: crate::event::Wish::Move(2, None), at: At::Key(format!("cell{}", start + 2)) }) }),
    ("dark-event-delete", |s| { dark(s); let d = when::today(s.offset); let start = d - when::weekday(d) as i64 + 1; event_open(s, 1201, Some(start)); s.menu = Some(Menu::Times { id: 1201, start, wish: crate::event::Wish::Trash, at: At::Key("more".into()) }) }),
    ("light-calendar-new", |s| { light(s); page(s, Page::One(Id::Calendar)); new_event(s) }),
    ("light-events-day", |s| {
        light(s);
        page(s, Page::One(Id::Calendar));
        events(s);
        let today = when::today(s.offset);
        let day = today - when::weekday(today) as i64 + 5;
        s.menu = Some(Menu::Day { day, whose: crate::apps::calendar::Whose::Plug(plug::num("calendar.sandstone"), None), at: At::Key(format!("cell{day}")) });
    }),
    ("light-calendar-typed", |s| {
        light(s);
        page(s, Page::One(Id::Calendar));
        new_event(s);
        if let Some(Menu::Name { edit, .. }) = &mut s.menu { *edit = crate::ui::typing("Team meeting 13:00 to 14:30 every week"); edit.anchor = edit.focus }
    }),
    ("dark-calendar-new", |s| { dark(s); page(s, Page::One(Id::Calendar)); new_event(s) }),
    ("light-calendar-shown", |s| { light(s); page(s, Page::One(Id::Calendar)); s.menu = Some(Menu::Shown { of: plug::num("calendar.sandstone"), at: At::Key("folders-shown".into()) }) }),
    ("light-tasks-team", |s| { light(s); plans(s, false); }),
    ("dark-tasks-team", |s| { dark(s); plans(s, false); }),
    ("light-tasks-folder", |s| { light(s); plans(s, false); plug::tell(s, "tasks.sandstone", None, "press", &[("what", "by folder")], 0.0) }),
    ("light-tasks", |s| { light(s); page(s, Page::One(Id::Tasks)) }),
    ("dark-tasks", |s| { dark(s); page(s, Page::One(Id::Tasks)); plug::tell(s, "tasks.sandstone", None, "press", &[("what", "done")], 0.0) }),
    ("light-plans", |s| { light(s); plans(s, false); }),
    ("dark-plans", |s| { dark(s); plans(s, false); }),
    ("light-project", |s| { light(s); project(s); let id = wedding(s); s.go(Scope::Folder(id)) }),
    ("dark-project", |s| { dark(s); project(s); let id = wedding(s); s.go(Scope::Folder(id)) }),
    ("light-project-page", |s| { light(s); updates(s); let id = wedding(s); s.look_in(Scope::Folder(id)); s.visit(Page::Project(id), &mut Tx::default()) }),
    ("light-project-updates", |s| { light(s); updates(s); let id = wedding(s); s.go(Scope::Folder(id)) }),
    ("dark-project-updates", |s| { dark(s); updates(s); let id = wedding(s); s.go(Scope::Folder(id)) }),
    ("light-project-write", |s| { light(s); updates(s); let id = wedding(s); s.go(Scope::Folder(id)); crate::updates::sample(s, id, crate::project::Health::Careful, "The guest list came in. Next is the seating plan.") }),
    ("dark-project-write", |s| { dark(s); updates(s); let id = wedding(s); s.go(Scope::Folder(id)); crate::updates::sample(s, id, crate::project::Health::Fine, "") }),
    ("light-project-due", |s| { light(s); project(s); let id = wedding(s); s.go(Scope::Folder(id)); crate::details::due(s, id, At::Key("project-due".into()), &mut Tx::default()) }),
    ("light-today", |s| { light(s); a_day(s); s.visit(Page::Today, &mut Tx::default()) }),
    ("dark-today", |s| { dark(s); a_day(s); others_calendars(s); s.visit(Page::Today, &mut Tx::default()) }),
    ("light-today-empty", |s| { light(s); s.apps.tasks = Default::default(); s.apps.tasks.read = true; for h in &mut s.notes { h.date = None } s.visit(Page::Today, &mut Tx::default()) }),
    ("light-projects", |s| { light(s); project(s); s.visit(Page::Projects, &mut Tx::default()) }),
    ("dark-projects", |s| { dark(s); project(s); s.visit(Page::Projects, &mut Tx::default()) }),
    ("light-templates", |s| { light(s); *s = { let look = s.prefs.clone(); let mut a = work(); a.set_prefs(|p, _| *p = look); a }; templates(s, "meeting") }),
    ("dark-templates", |s| { dark(s); templated(s); templates(s, "decision") }),
    ("light-templates-list", |s| { light(s); templated(s); crate::templates::open(s, false, &mut Tx::default()) }),
    ("light-templates-own", |s| { light(s); templated(s); crate::templates::open(s, false, &mut Tx::default()); if let Some(Over::Templates(w)) = &mut s.over { w.page = true } }),
    ("light-templates-project", |s| { light(s); project(s); templates(s, "website") }),
    ("dark-templates-project", |s| { dark(s); project(s); templates(s, "event") }),
    ("light-templates-wrong", |s| { light(s); project(s); templates(s, "move"); if let Some(Over::Templates(w)) = &mut s.over && let Some(x) = &mut w.starter { x.day = TextEdit::new("whenever") } }),
    ("light-templates-saved", |s| { light(s); templated(s); crate::templates::open(s, true, &mut Tx::default()); if let Some(Over::Templates(w)) = &mut s.over { w.page = true } }),
    ("light-template-offer", |s| { light(s); project(s); s.go(Scope::Inbox); s.new_note(&mut Tx::default()) }),
    ("dark-template-offer", |s| { dark(s); project(s); s.go(Scope::Inbox); s.new_note(&mut Tx::default()) }),
    ("light-template-open", |s| { light(s); templated(s); let f = s.folders.iter().find(|f| f.templates).map(|f| f.id).unwrap_or_default(); s.go(Scope::Folder(f)); if let Some(n) = s.notes.iter().find(|h| h.folder == Some(f)).map(|h| h.id) { s.read_note(n, &mut Tx::default()) } }),
    ("dark-template-open", |s| { dark(s); templated(s); let f = s.folders.iter().find(|f| f.templates).map(|f| f.id).unwrap_or_default(); s.go(Scope::Folder(f)); if let Some(n) = s.notes.iter().find(|h| h.folder == Some(f)).map(|h| h.id) { s.read_note(n, &mut Tx::default()) } }),
    ("light-starter", |s| { light(s); starter(s) }),
    ("dark-starter", |s| { dark(s); starter(s) }),
    ("light-reminders", |s| { light(s); plans(s, false); s.remind.allowed = Some(rune_notify::Permission::Denied); s.menu = Some(Menu::About { app: Id::Tasks, at: At::Key("app-more".into()) }) }),
    ("light-plans-note", |s| { light(s); plans(s, true); }),
    ("dark-plans-note", |s| { dark(s); plans(s, true); }),
    ("light-plan-typed", |s| {
        light(s);
        plans(s, true);
        if let Some((_, id)) = task_id(s, "Order beans") {
            s.doc.caret(id, 11);
            s.doc.enter(0.0);
            s.doc.type_text("Wipe the shelves @Vesna every monday at 9", 0.0);
            crate::planned::follow(s, true);
        }
    }),
    ("light-plan-menu", |s| { light(s); plans(s, true); if let Some((note, id)) = task_id(s, "Clean the oven") { crate::planned::open(s, note, id, At::Key(format!("plan{id:x}")), &mut rune::Tx::default()) } }),
    ("light-plan-remark", |s| { light(s); let (note, id) = listed(s, "Clean the oven"); crate::remarks::on_line(s, note, id, &mut rune::Tx::default()) }),
    ("dark-plan-remark", |s| { dark(s); let (note, id) = listed(s, "Clean the oven"); crate::remarks::on_line(s, note, id, &mut rune::Tx::default()) }),
    ("dark-plan-menu", |s| { dark(s); plans(s, true); if let Some((note, id)) = task_id(s, "Clean the oven") { crate::planned::open(s, note, id, At::Key(format!("plan{id:x}")), &mut rune::Tx::default()) } }),
    ("light-plan-drag", |s| { light(s); plans(s, false); s.drop_day = Some(Some(s.wall().day() + 2)); hand(s, crate::drag::What::Task(1), "Send the prices to the printer", [300.0, 640.0]) }),
    ("dark-plan-drag", |s| { dark(s); plans(s, false); s.drop_day = Some(Some(s.wall().day() + 2)); hand(s, crate::drag::What::Task(1), "Send the prices to the printer", [300.0, 640.0]) }),
    ("light-tray", |s| { light(s); let f = s.folders.first().map(|f| f.id); s.step(crate::phone::Stop::List(Scope::All)); s.drop_on = f.map(Scope::Folder); hand(s, crate::drag::What::Note(1), "Harbour Tower", [200.0, 620.0]) }),
    ("dark-tray", |s| { dark(s); let f = s.folders.first().map(|f| f.id); s.step(crate::phone::Stop::List(Scope::All)); s.drop_on = f.map(Scope::Folder); hand(s, crate::drag::What::Note(1), "Harbour Tower", [200.0, 620.0]) }),
    ("light-rows-all", |s| { light(s); page(s, Page::One(Id::Table)); full_cards(s) }),
    ("light-rows-tags", |s| { light(s); page(s, Page::One(Id::Table)); full_cards(s); s.menu = Some(Menu::PlugMenu { of: plug::num("table.sandstone"), place: None, menu: "tags".into(), at: At::Key("plug-table.sandstone-page:tags".into()) }) }),
    ("light-rows-tag", |s| { light(s); page(s, Page::One(Id::Table)); full_cards(s); plug::tell(s, "table.sandstone", None, "press", &[("what", "tag client")], 0.0) }),
    ("dark-rows-all", |s| { dark(s); page(s, Page::One(Id::Table)); full_cards(s); s.show_folder(Id::Table, Some(2)) }),
    ("light-rows", |s| { light(s); page(s, Page::One(Id::Table)) }),
    ("dark-rows", |s| { dark(s); page(s, Page::One(Id::Table)); s.show_folder(Id::Table, Some(2)) }),
    ("light-rows-status", |s| { light(s); page(s, Page::One(Id::Table)); s.menu = Some(Menu::Status { id: 2, at: At::Key("ts2".into()) }) }),
    ("dark-rows-date", |s| { dark(s); page(s, Page::One(Id::Table)); s.menu = Some(Menu::Date { id: 2, at: At::Key("td2".into()), d: crate::details::dating(s, 2) }) }),
    ("light-folder-empty", |s| { light(s); let f = s.add_folder("New website", None); s.go(Scope::Folder(f)) }),
    ("dark-folder-empty", |s| { dark(s); let f = s.add_folder("New website", None); s.go(Scope::Folder(f)) }),
    ("light-project-new", |s| { light(s); page(s, Page::Notes); let f = s.add_folder("New website", None); s.change_folder(f, |f| f.project = Some(crate::project::Health::Unsaid)); s.look_in(Scope::Folder(f)); s.visit(Page::Project(f), &mut Tx::default()) }),
    ("dark-project-new", |s| { dark(s); page(s, Page::Notes); let f = s.add_folder("New website", None); s.change_folder(f, |f| f.project = Some(crate::project::Health::Unsaid)); s.look_in(Scope::Folder(f)); s.visit(Page::Project(f), &mut Tx::default()) }),
    ("light-rows-empty", |s| { light(s); page(s, Page::One(Id::Table)); let f = s.add_folder("Garden", None); s.show_folder(Id::Table, Some(f)) }),
    ("dark-rows-empty", |s| { dark(s); page(s, Page::One(Id::Table)); let f = s.add_folder("Garden", None); s.show_folder(Id::Table, Some(f)) }),
    ("light-rows-note", |s| { light(s); rows_note(s) }),
    ("dark-rows-note", |s| { dark(s); rows_note(s) }),
    ("light-canvas", |s| { light(s); canvas_does(s, 900, "choose 5") }),
    ("dark-canvas", |s| { dark(s); canvas(s, 901, |_| {}) }),
    ("light-canvas-system", |s| { light(s); canvas(s, 901, |_| {}) }),
    ("dark-canvas-tower", |s| { dark(s); canvas_does(s, 900, "choose 9") }),
    ("light-canvas-shapes", |s| { light(s); canvas_does(s, 901, "shape") }),
    ("dark-canvas-shapes", |s| { dark(s); canvas_does(s, 901, "shape") }),
    ("light-kanban-adds", |s| { light(s); adds(s, "Ask about the lift shaft") }),
    ("dark-kanban-adds", |s| { dark(s); adds(s, "") }),
    ("light-canvas-pictures", |s| { light(s); photos(s) }),
    ("dark-canvas-pictures", |s| { dark(s); photos(s) }),
    ("light-canvas-sizes", |s| { light(s); sized(s, "28") }),
    ("dark-canvas-sizes", |s| { dark(s); sized(s, "28") }),
    ("light-canvas-sizes-small", |s| { light(s); sized(s, "2c") }),
    ("light-canvas-icons", |s| { light(s); canvas_does(s, 900, "shape"); plug::tell(s, plug::of_app(Id::Canvas).unwrap_or_default(), None, "press", &[("what", "group Nature and food")], 0.0) }),
    ("light-canvas-arrow", |s| { light(s); canvas_does(s, 900, "choose d") }),
    ("light-canvas-area", |s| { light(s); canvas_does(s, 900, "choose 2") }),
    ("light-canvas-link", |s| { light(s); canvas_does(s, 900, "choose 9"); plug::command(s, plug::num("canvas.sandstone"), "link", &mut Tx::default()) }),
    ("light-canvas-empty", |s| { light(s); canvas_does(s, 900, "new") }),
    ("light-canvas-menu", |s| { light(s); canvas_does(s, 900, "menu canvases") }),
    ("light-canvas-note", |s| { light(s); canvas_does(s, 900, "note") }),
    ("light-canvas-lines", |s| { light(s); canvas_does(s, 901, "text") }),
    ("dark-canvas-lines", |s| { dark(s); canvas_does(s, 901, "text") }),
    ("light-offer-canvas", |s| { light(s); page(s, Page::Apps); s.lose_app(Id::Canvas); s.over = Some(Over::Offer(Id::Canvas)) }),
    ("light-keys-canvas", |s| { light(s); page(s, Page::One(Id::Canvas)); shortcuts(s, Tab::App(Id::Canvas), "", None) }),
    ("light-keys-kanban", |s| { light(s); page(s, Page::One(Id::Kanban)); shortcuts(s, Tab::App(Id::Kanban), "", None) }),
    ("light", |s| light(s)),
    ("dark", |s| dark(s)),
    ("light-selected", |s| { light(s); select_some(s) }),
    ("dark-selected", |s| { dark(s); select_some(s) }),
    ("light-new", |s| { light(s); blank(s) }),
    ("dark-empty", |s| { dark(s); s.notes.clear(); s.folders.clear(); s.open = None; s.welcome = false; s.relist() }),
    ("light-first", |s| { light(s); first(s) }),
    ("dark-first", |s| { dark(s); first(s) }),
    ("light-first-sync", |s| { light(s); first(s); s.sync.place = Some("test".into()) }),
    ("dark-first-sync", |s| { dark(s); first(s); s.sync.place = Some("test".into()) }),
    ("light-first-import", |s| { light(s); first(s); s.sync.place = Some("test".into()); s.archie.wants = true }),
    ("light-first-coming", |s| { light(s); coming(s); s.welcome = true }),
    ("dark-first-coming", |s| { dark(s); coming(s) }),
    ("light-picture-coming", |s| { light(s); together(s); pictured_as(s, 1, "harbour", Width::Page, "South corner, 14 October") }),
    ("dark-picture-gone", |s| { dark(s); pictured_as(s, 1, "harbour", Width::Page, "South corner, 14 October") }),
    ("light-bring", |s| { light(s); s.over = Some(Over::Bring(Box::new(Bring::From))) }),
    ("dark-bring", |s| { dark(s); s.over = Some(Over::Bring(Box::new(Bring::From))) }),
    ("light-bring-notion", |s| { light(s); s.over = Some(Over::Bring(Box::new(Bring::How(crate::bring::Source::Notion)))) }),
    ("dark-bring-evernote", |s| { dark(s); s.over = Some(Over::Bring(Box::new(Bring::How(crate::bring::Source::Evernote)))) }),
    ("light-bring-vaults", |s| { light(s); s.over = Some(Over::Bring(Box::new(Bring::Vaults(vaults())))) }),
    ("dark-bring-vaults", |s| { dark(s); s.over = Some(Over::Bring(Box::new(Bring::Vaults(vaults())))) }),
    ("light-bring-first", |s| { light(s); first(s); s.over = Some(Over::Bring(Box::new(Bring::From))) }),
    ("light-bringing", |s| { light(s); s.over = Some(Over::Bring(Box::new(Bring::From))); s.bringing = Some(crate::bring::Bringing::shown(1240, 3816, 212)) }),
    ("dark-bringing", |s| { dark(s); s.over = Some(Over::Bring(Box::new(Bring::From))); s.bringing = Some(crate::bring::Bringing::shown(0, 0, 0)) }),
    ("light-bring-left", |s| { light(s); s.over = Some(Over::Bring(Box::new(Bring::Left { came: 3816, also: vec!["42 folders".into(), "212 pictures and files".into()], left: left() }))) }),
    ("dark-bring-none", |s| {
        dark(s);
        s.over = Some(Over::Bring(Box::new(Bring::Left { came: 0, also: Vec::new(), left: vec!["There are no notes in that file. Evernote makes one with Export, as an .enex file".into()] })));
    }),
    ("light-bring-again", |s| { light(s); s.over = Some(Over::Bring(Box::new(Bring::Left { came: 1441, also: vec!["80 folders".into(), "87 pictures and files".into(), "14 canvases, in Canvas".into(), "The 1,406 notes from last time are in Trash".into(), "3 notes you changed here were kept too".into()], left: Vec::new() }))) }),
    ("light-bringing-side", |s| { light(s); s.bringing = Some(crate::bring::Bringing::shown(1240, 3816, 212)) }),
    ("dark-bringing-side", |s| { dark(s); s.bringing = Some(crate::bring::Bringing::shown(0, 0, 0)) }),
    ("light-picks-notes", |s| { light(s); s.picks = crate::picks::Picks { ids: vec![3], notes: s.notes.iter().take(3).map(|h| h.id).collect(), list: true, ..Default::default() } }),
    ("dark-picks-each", |s| { dark(s); s.picks = crate::picks::Picks { notes: s.notes.iter().take(2).map(|h| h.id).collect(), each: true, list: true, ..Default::default() } }),
    ("light-picks", |s| { light(s); s.picks.ids = vec![2, 3, 7] }),
    ("dark-picks", |s| { dark(s); s.picks.ids = vec![2, 3, 7]; s.menu = Some(Menu::Picked { at: At::Key("folder3".into()) }) }),
    ("light-folder", |s| { light(s); s.go(Scope::Folder(4)); s.menu = Some(Menu::Folder { id: 4, at: At::Key("folder-menu".into()) }) }),
    ("dark-folder", |s| { dark(s); s.go(Scope::Folder(4)); s.menu = Some(Menu::Folder { id: 4, at: At::Key("folder-menu".into()) }) }),
    ("light-name", |s| {
        light(s);
        s.menu = Some(Menu::Name { what: crate::popup::Naming::New { parent: None, space: None, section: None }, at: At::Key("add-folder".into()), edit: rune::TextEdit::new("") });
    }),
    ("light-quick", |s| { light(s); (s.quick.here, s.quick.edit) = (true, rune::TextEdit::new("Ask Ines about the attic ladder")); s.quick.edit.focused = true }),
    ("dark-quick", |s| { dark(s); (s.quick.here, s.quick.edit.focused) = (true, true) }),
    ("light-keys", |s| { light(s); shortcuts(s, Tab::Everywhere, "", None) }),
    ("dark-keys", |s| { dark(s); shortcuts(s, Tab::Notes, "", Some("notes_pin")) }),
    ("light-keys-changed", |s| {
        light(s);
        s.keys.give("notes_pin", "m");
        shortcuts(s, Tab::Notes, "", None);
    }),
    ("light-keys-find", |s| { light(s); shortcuts(s, Tab::Notes, "move", None) }),
    ("light-keys-writing", |s| { light(s); shortcuts(s, Tab::Writing, "", None) }),
    ("light-vim", |s| { light(s); vim(s, "jw") }),
    ("dark-vim-visual", |s| { dark(s); vim(s, "jwvee") }),
    ("light-vim-lines", |s| { light(s); vim(s, "jVj") }),
    ("light-vim-insert", |s| { light(s); vim(s, "jwi") }),
    ("light-vim-long", |s| { light(s); s.under = crate::app::Under::Title; vim(s, "/keep the original stair as it is") }),
    ("light-vim-quiet", |s| { light(s); vim(s, "jwi"); s.letters = 9 }),
    ("light-vim-count", |s| { light(s); vim(s, "j2d") }),
    ("light-vim-seek", |s| { light(s); vim(s, "/stair") }),
    ("light-keys-vim", |s| { light(s); s.set_prefs(|p, _| p.vim = true); shortcuts(s, Tab::Vim, "", None) }),
    ("light-next", |s| { light(s); s.seq = Some(crate::actions::Seq { keys: "g".into(), shown: true, until: 600.0 }) }),
    ("dark-next", |s| { dark(s); spaces(s); s.seq = Some(crate::actions::Seq { keys: "g".into(), shown: true, until: 600.0 }) }),
    ("light-sections", |s| { light(s); sections(s) }),
    ("dark-sections", |s| { dark(s); sections(s) }),
    ("light-section-menu", |s| { light(s); sections(s); let id = s.sections[1].id; s.menu = Some(Menu::Section { id, at: At::Key(crate::sections::key(id)) }) }),
    ("light-section-choose", |s| { light(s); sections(s); s.menu = Some(Menu::Sections { ids: vec![4], at: At::Key("folder4".into()) }) }),
    ("light-library-sections", |s| { light(s); sections(s); library(s) }),
    ("light-alone", |s| { light(s); switcher(s) }),
    ("light-spaces", |s| { light(s); spaces(s); }),
    ("light-switcher", |s| { light(s); spaces(s); switcher(s) }),
    ("light-studio", |s| studio(s)),
    ("light-studio-switcher", |s| { studio(s); switcher(s) }),
    ("dark-studio-switcher", |s| { studio(s); dark(s); switcher(s) }),
    ("light-badge", |s| { studio(s); badges(s); badge_menu(s) }),
    ("dark-badge", |s| { studio(s); dark(s); badges(s); badge_menu(s) }),
    ("light-badges", |s| { studio(s); badges(s); switcher(s) }),
    ("dark-badges", |s| { studio(s); dark(s); badges(s); switcher(s) }),
    ("light-unspace", |s| { studio(s); badges(s); unspace(s) }),
    ("dark-unspace", |s| { studio(s); dark(s); badges(s); unspace(s) }),
    ("light-space-name", |s| {
        light(s);
        spaces(s);
        s.menu = Some(Menu::Name { what: crate::popup::Naming::NewSpace, at: At::Key("space".into()), edit: rune::TextEdit::new("") });
    }),
    ("light-space-empty", |s| {
        light(s);
        spaces(s);
        let id = s.add_space("Family");
        s.enter(crate::spaces::Within::Only(Some(id)));
    }),
    ("light-none-kanban", |s| { light(s); spaces(s); let id = s.add_space("Family"); s.enter(crate::spaces::Within::Only(Some(id))); s.visit(Page::One(Id::Kanban), &mut Tx::default()) }),
    ("light-none-tasks", |s| { light(s); spaces(s); let id = s.add_space("Family"); s.enter(crate::spaces::Within::Only(Some(id))); s.visit(Page::One(Id::Tasks), &mut Tx::default()) }),
    ("light-none-projects", |s| { light(s); spaces(s); let id = s.add_space("Family"); s.enter(crate::spaces::Within::Only(Some(id))); s.visit(Page::Projects, &mut Tx::default()) }),
    ("dark-none-kanban", |s| { dark(s); spaces(s); let id = s.add_space("Family"); s.enter(crate::spaces::Within::Only(Some(id))); s.visit(Page::One(Id::Kanban), &mut Tx::default()) }),
    ("dark-none-tasks", |s| { dark(s); spaces(s); let id = s.add_space("Family"); s.enter(crate::spaces::Within::Only(Some(id))); s.visit(Page::One(Id::Tasks), &mut Tx::default()) }),
    ("dark-none-projects", |s| { dark(s); spaces(s); let id = s.add_space("Family"); s.enter(crate::spaces::Within::Only(Some(id))); s.visit(Page::Projects, &mut Tx::default()) }),
    ("dark-space-empty", |s| { dark(s); spaces(s); let id = s.add_space("Family"); s.enter(crate::spaces::Within::Only(Some(id))); }),
    ("light-studio-find", |s| {
        studio(s);
        search(s, "facade");
        if let Some(f) = &mut s.find {
            f.others = 12;
        }
    }),
    ("light-studio-move", |s| { studio(s); s.menu = Some(Menu::Move { id: 1, at: At::Key("crumb".into()), edit: rune::TextEdit::new(""), pick: 1 }) }),
    ("light-more", |s| { light(s); s.menu = Some(Menu::More { at: At::Key("more".into()) }) }),
    ("light-move", |s| { light(s); s.menu = Some(Menu::Move { id: 1, at: At::Key("crumb".into()), edit: rune::TextEdit::new(""), pick: 2 }) }),
    ("light-recipes", |s| { light(s); s.go(Scope::Folder(6)) }),
    ("light-toast", |s| {
        light(s);
        s.toast = Some(crate::library::Toast { words: "Moved to Trash".into(), undo: Some(crate::library::Undo::notes(vec![s.notes[1].clone()])), until: 60.0, seen: None });
    }),
    ("light-find", |s| { light(s); search(s, "facade") }),
    ("dark-find", |s| { dark(s); search(s, "facade") }),
    ("light-find-canvas", |s| { light(s); search_drawn(s, "finish") }),
    ("dark-find-canvas", |s| { dark(s); search_drawn(s, "harbour") }),
    ("light-find-empty", |s| { light(s); search(s, "") }),
    ("light-quiet", |s| { light(s); s.letters = 9; let id = s.doc.blocks()[1].id; s.doc.caret(id, 120) }),
    // For a window narrower than 900 points.
    ("light-drawer", |s| { light(s); s.drawer = true }),
    ("light-note-board", |s| { light(s); inset(s, &[(Id::Kanban, 2)], true) }),
    ("dark-note-board", |s| { dark(s); inset(s, &[(Id::Kanban, 3)], false) }),
    ("light-note-month", |s| { light(s); inset(s, &[(Id::Calendar, 2)], false) }),
    ("dark-note-month", |s| { dark(s); inset(s, &[(Id::Calendar, 0)], true) }),
    ("light-note-drawing", |s| { light(s); inset(s, &[(Id::Canvas, 900), (Id::Canvas, 77)], false) }),
    ("dark-note-drawing", |s| { dark(s); inset(s, &[(Id::Canvas, 901), (Id::Kanban, 999)], true) }),
    ("light-note-small", |s| { light(s); inset(s, &[(Id::Calendar, 2), (Id::Kanban, 3), (Id::Canvas, 900)], true); s.next_panels(); s.next_panels(); }),
    ("light-note-gone", |s| { light(s); inset(s, &[(Id::Kanban, 2), (Id::Calendar, 2), (Id::Canvas, 900)], false); s.lose_app(Id::Kanban); s.lose_app(Id::Canvas) }),
    ("light-plug-habits", |s| { light(s); plug_page(s, "habits") }),
    ("dark-plug-habits", |s| { dark(s); plug_page(s, "habits") }),
    ("light-plug-habits-new", |s| { light(s); plug_page(s, "habits"); *s.plugs.kept("habits.sandstone").lock().unwrap() = plug::Kept::default() }),
    ("light-plug-habits-change", |s| { light(s); plug_page(s, "habits"); plug::tell(s, "habits.sandstone", None, "press", &[("what", "open h4")], 0.0) }),
    ("light-plug-focus", |s| { light(s); plug_page(s, "focus") }),
    ("dark-plug-focus", |s| { dark(s); plug_page(s, "focus") }),
    ("light-plug-focus-on", |s| { light(s); plug_page(s, "focus"); focusing(s, r#""minutes":25,"on":"Facade drawings""#, 9) }),
    ("dark-plug-focus-rest", |s| { dark(s); plug_page(s, "focus"); focusing(s, r#""minutes":15,"on":"Facade drawings","rest":true"#, 4) }),
    ("light-plug-focus-new", |s| { light(s); plug_page(s, "focus"); *s.plugs.kept("focus.sandstone").lock().unwrap() = plug::Kept::default() }),
    ("light-plug-writing", |s| { light(s); plug_page(s, "writing") }),
    ("dark-plug-writing", |s| { dark(s); plug_page(s, "writing") }),
    ("light-plug-rates", |s| { light(s); plug_page(s, "rates") }),
    ("dark-plug-rates", |s| { dark(s); plug_page(s, "rates") }),
    #[cfg(feature = "tooling")]
    #[cfg(feature = "tooling")]
    #[cfg(feature = "tooling")]
    #[cfg(feature = "tooling")]
    #[cfg(feature = "tooling")]
    #[cfg(feature = "tooling")]
    #[cfg(feature = "tooling")]
    #[cfg(feature = "tooling")]
    #[cfg(feature = "tooling")]
    #[cfg(feature = "tooling")]
    #[cfg(feature = "tooling")]
    ("light-plug-stage-people", |s| { light(s); plug_stage_people(s, false) }),
    #[cfg(feature = "tooling")]
    ("dark-plug-stage-people", |s| { dark(s); plug_stage_people(s, false) }),
    #[cfg(feature = "tooling")]
    ("light-plug-stage-follow", |s| { light(s); plug_stage_people(s, true) }),
    ("light-plug-note", |s| { light(s); plug_note(s, &["habits", "focus", "rates"]) }),
    ("dark-plug-note", |s| { dark(s); plug_note(s, &["habits", "focus", "rates"]) }),
    ("light-plug-offer", |s| { light(s); plug_offer(s, PLANTS, plug::From::Checked) }),
    ("dark-plug-offer", |s| { dark(s); plug_offer(s, PLANTS, plug::From::Checked) }),
    ("light-plug-unknown", |s| { light(s); plug_offer(s, PLANTS, plug::From::Nobody) }),
    ("light-plug-ours", |s| { light(s); page(s, Page::Apps); let a = plug::ours("habits.sandstone").unwrap().1; s.over = Some(Over::Plug(Box::new(plug::window::Win::fresh(s, a, Vec::new().into(), plug::From::Us, None)))) }),
    ("light-plug-settings", |s| { light(s); plug_page(s, "writing"); s.over = plug::window::Win::of(s, "writing.sandstone").map(|w| Over::Plug(Box::new(w))) }),
    ("light-plug-stopped", |s| { light(s); plug_page(s, "habits"); plug::end(s, "habits.sandstone", "It took too long.".into()) }),
    ("light-plug-shelf", |s| { light(s); page(s, Page::Apps); plugs(s, &["habits", "focus"]) }),
    ("light-dash", |s| { light(s); dashes(s, &["email"]) }),
    ("dark-dash", |s| { dark(s); dashes(s, &["email"]) }),
    ("light-dash-sales", |s| { light(s); dashes(s, &["sales"]) }),
    ("light-dash-site", |s| { light(s); dashes(s, &["site"]) }),
    ("dark-dash-site", |s| { dark(s); dashes(s, &["resend"]) }),
    ("light-dash-own", |s| { light(s); dashes(s, &["own", "sheet"]) }),
    ("light-dash-notes", |s| { light(s); dashes(s, &["project", "board"]) }),
    ("light-dash-table", |s| { light(s); dashes(s, &["habit"]) }),
    ("light-dash-plain", |s| { light(s); dashes(s, &["email"]); let b = dash_at(s, 0); s.dash.plain.insert(b); }),
    ("light-dash-allow", |s| { light(s); dashes(s, &["money", "github"]) }),
    ("dark-dash-got", |s| { dark(s); dashes(s, &["money"]); for n in ["usd", "gbp"] { let b = dash_at(s, 0); feed::pretend(s, b, n, 700, Ok(gallery::made_up("money", n))) } }),
    ("light-dash-stops", |s| { light(s); dashes(s, &["money", "github"]); stops(s) }),
    ("light-dash-wrong", |s| { light(s); dashes(s, &["email"]); let b = dash_at(s, 0); s.doc.set_source(b, "dashboard \"Cold email\" {\n  from x { json { \"sent\": 4 } }\n  number \"Sent\" { show sent }\n  number \"Replied\" { show replies }\n  bar \"By day\" { rows sent }\n}", 0.0); }),
    ("light-dash-menu", |s| { light(s); dashes(s, &["email"]); let block = dash_at(s, 0); s.picked = Some(block); s.menu = Some(Menu::Dash { block, at: At::Key(format!("dash-menu{block:x}")) }) }),
    ("light-dash-new", |s| { light(s); win(s, Win::fresh()) }),
    ("dark-dash-new", |s| { dark(s); win(s, Win::fresh()) }),
    ("light-dash-web", |s| { light(s); win(s, Win::asking(Kind2::Web, "https://api.example.com/stats", None, None)) }),
    ("light-dash-web-wrong", |s| { light(s); win(s, Win::asking(Kind2::Web, "stats", None, Some("Type an address that begins with https://"))) }),
    ("light-dash-tools", |s| { light(s); win(s, Win::asking(Kind2::Mcp, "https://mcp.example.com/mcp", Some(tools()), None)) }),
    ("dark-dash-sign", |s| { dark(s); win(s, Win::asking(Kind2::Mcp, "https://mcp.example.com/mcp", None, None).signs()) }),
    ("light-dash-write", |s| { light(s); win(s, Win::writing(gallery::STARTS[0].source).show_look()) }),
    ("dark-dash-write", |s| { dark(s); win(s, Win::writing(gallery::STARTS[1].source).show_look()) }),
    ("light-dash-lines", |s| { light(s); win(s, Win::writing(&gallery::STARTS[0].source.replace("show sofar.sent;", "show sofar.snet;"))) }),
    ("light-dash-empty", |s| { light(s); win(s, Win::writing("")) }),
    ("light-dash-key", |s| { light(s); dashes(s, &["email"]); win(s, Win::fresh().key("api.example.com", "", None)) }),
    ("dark-dash-key", |s| { dark(s); win(s, Win::fresh().key("api.example.com", "Work", Some("That isn\u{2019}t a key. It is one word without spaces"))) }),
    ("light-dash-get", |s| { light(s); together(s); crate::dash::hand::pretend(s, "K7QF92MXAB01"); win(s, Win::fresh().key("api.example.com", "", None).gets()) }),
    ("dark-dash-get", |s| { dark(s); together(s); crate::dash::hand::pretend(s, "K7QF92MXAB01"); s.sync.away = true; s.sync.now = crate::sync::line::Now::Offline; win(s, Win::fresh().key("api.example.com", "", None).gets()) }),
    ("light-dash-give", |s| { light(s); together(s); crate::dash::hand::pretend(s, ""); win(s, Win::keys(&["api.example.com"]).gives("K7QF 92MX", None)) }),
    ("dark-dash-give", |s| { dark(s); together(s); crate::dash::hand::pretend(s, ""); win(s, Win::keys(&["api.example.com"]).gives("K7QF 92MX AB0", Some("The code has 12 letters and numbers"))) }),
    ("light-dash-give-none", |s| { light(s); together(s); win(s, Win::keys(&["api.example.com"]).gives("", None)) }),
    ("light-dash-far", |s| { light(s); dashes(s, &["money", "github"]); stops(s); let url = crate::dash::board::plan(s.doc.blocks().iter().find(|b| b.kind == Kind::Dash).unwrap().edit.text.as_str()).unwrap().asks[1].of.url().unwrap().to_owned(); s.dash.signing = Some((url, Default::default())); s.dash.far = Some("login.another-place.example".into()) }),
    ("light-leave", |s| { light(s); dashes(s, &["email"]); crate::leave::show(s, "dash", "the dashboard \u{201c}Cold email\u{201d}", "https://statistics.example.com/see?from=sandstone&note=Harbour%20Tower%20is%20late%20and%20the%20client%20does%20not%20know%20it%20yet", &mut Tx::default()) }),
    ("dark-leave", |s| { dark(s); plug_page(s, "habits"); crate::leave::show(s, "plug", "Plant diary", "https://plants.example.com/fern", &mut Tx::default()) }),
    ("light-dash-keys", |s| { light(s); win(s, Win::keys(&["api.resend.com", "api.example.com/Work", "mcp https://mcp.example.com/mcp"])) }),
    ("dark-dash-keys", |s| { dark(s); win(s, Win::keys(&[])) }),
    ("dark-note-menu", |s| { dark(s); inset(s, &[(Id::Kanban, 2)], true); let block = s.doc.blocks()[2].id; s.menu = Some(Menu::Inset { block, at: At::Key(format!("inset-of{block:x}")) }) }),
    ("light-way", |s| { light(s); way(s, Page::One(Id::Kanban)) }),
    ("dark-way", |s| { dark(s); way(s, Page::One(Id::Kanban)) }),
    ("light-way-project", |s| { light(s); project(s); let id = wedding(s); s.change_folder(id, |f| f.name = named("Mila and Jonas, 14 June, Oak Hill")); s.look_in(Scope::Folder(id)); s.visit(Page::Project(id), &mut Tx::default()); s.read_note(950, &mut Tx::default()) }),
    ("dark-way-note", |s| { dark(s); together(s); s.place(1, |h| h.title = named("What we said to the city about the facade and the bronze screen")); s.read_note(3, &mut Tx::default()) }),
    ("light-everybody", |s| { light(s); vendors(s); s.visit(Page::One(Id::People), &mut Tx::default()) }),
    ("dark-everybody", |s| { dark(s); vendors(s); s.visit(Page::One(Id::People), &mut Tx::default()) }),
    ("light-nobody", |s| { light(s); page(s, Page::One(Id::People)) }),
    ("dark-nobody", |s| { dark(s); page(s, Page::One(Id::People)) }),
    ("light-people-found", |s| { light(s); people_with(s, "ph") }),
    ("dark-people-found", |s| { dark(s); people_with(s, "ph") }),
    ("light-people-none", |s| { light(s); people_with(s, "beekeeper") }),
    ("light-plug-people", |s| { light(s); plug_offer(s, CARDS, plug::From::Checked) }),
    ("dark-plug-people-change", |s| { dark(s); plug_offer(s, &CARDS.replace("\"read\"", "\"change\""), plug::From::Nobody) }),
    ("light-florist", |s| { light(s); florist(s) }),
    ("dark-florist", |s| { dark(s); florist(s) }),
    ("light-person-card", |s| { light(s); florist(s); s.note(970).is_some().then(|| crate::who::edit(s, 970, At::Key("card".into()), &mut Tx::default())); }),
    ("light-forget", |s| { light(s); florist(s); s.saver.settle(std::time::Duration::from_secs(5)); crate::who::ask_forget(s, 970, At::Key("card".into()), &mut Tx::default()) }),
    ("light-contacts", |s| { light(s); contacts(s) }),
    ("dark-contacts", |s| { dark(s); contacts(s) }),
    ("light-at", |s| { light(s); vendors(s); crate::format::people_for_picture(s, "") }),
    ("light-at-none", |s| { light(s); vendors(s); crate::format::people_for_picture(s, "Emil") }),
    ("light-mate", |s| { light(s); mate(s, 4) }),
    ("dark-mate", |s| { dark(s); mate(s, 4) }),
    ("light-mate-free", |s| { light(s); mate(s, 5) }),
    ("light-remark-at", |s| { light(s); remarks(s); crate::remarks::names_for_picture(s, "Can this wait, @") }),
    ("dark-remark-at", |s| { dark(s); remarks(s); crate::remarks::names_for_picture(s, "Can this wait, @") }),
    ("light-slash", |s| { light(s); crate::format::open_for_picture(s, 1) }),
    ("light-link-note", |s| { light(s); crate::format::notes_for_picture(s, "") }),
    ("light-link-find", |s| { light(s); crate::format::notes_for_picture(s, "st") }),
    ("dark-link-find", |s| { dark(s); crate::format::notes_for_picture(s, "li") }),
    ("light-mentioned", |s| { light(s); linked(s) }),
    ("dark-mentioned", |s| { dark(s); linked(s) }),
    ("light-link-open", |s| {
        light(s);
        linked(s);
        let id = s.doc.blocks()[1].id;
        s.link = Some(crate::app::LinkBar { edit: rune::TextEdit::new(""), at: [696.0, 219.0], had_link: true, note: Some(2), mate: None });
        s.doc.caret(id, 4);
    }),
    ("light-table", |s| { light(s); tabled(s, 6) }),
    ("light-facts", |s| { light(s); facts(s) }),
    ("dark-facts", |s| { dark(s); facts(s) }),
    ("dark-table", |s| { dark(s); tabled(s, 6) }),
    ("light-table-menu", |s| {
        light(s);
        tabled(s, 6);
        s.menu = Some(Menu::Table { at: At::Key("table-menu".into()) });
    }),
    ("light-table-new", |s| {
        light(s);
        tabled(s, 6);
        for i in 2..12 {
            let id = s.doc.blocks()[i].id;
            s.doc.edit_mut(id).unwrap().text.clear();
        }
        let id = s.doc.blocks()[2].id;
        s.doc.caret(id, 0);
    }),
    ("light-code", |s| { light(s); coded(s) }),
    ("dark-code", |s| { dark(s); coded(s) }),
    ("light-seek", |s| { light(s); sought(s) }),
    ("dark-seek", |s| { dark(s); sought(s) }),
    ("light-see-words", |s| { light(s); filed(s); see(s, "Lease, Harbour Tower.docx", "lease.docx") }),
    ("dark-see-words", |s| { dark(s); filed(s); see(s, "Lease, Harbour Tower.docx", "lease.docx") }),
    ("light-see-sheet", |s| { light(s); filed(s); see_sheet(s) }),
    ("dark-see-sheet", |s| { dark(s); filed(s); see_sheet(s) }),
    ("light-see-code", |s| { light(s); filed(s); see_here(s, "photo.rs", include_bytes!("pictures.rs")) }),
    ("dark-see-code", |s| { dark(s); filed(s); see_here(s, "photo.rs", include_bytes!("pictures.rs")) }),
    ("light-see-pages", |s| { light(s); filed(s); crate::see::show_paper(s, "Planning application, second round.pdf", Box::new(Print(12))) }),
    ("dark-see-pages", |s| { dark(s); filed(s); crate::see::show_paper(s, "Planning application, second round.pdf", Box::new(Print(12))) }),
    ("light-see-picture", |s| { light(s); filed(s); let b = photo("harbour"); see_here(s, "Harbour.jpg", &b) }),
    ("light-see-first", |s| { light(s); filed(s); see(s, "Plan.pages", "plan.pages") }),
    ("light-see-sound", |s| { light(s); filed(s); see(s, "Call with the consultant.m4a", "call.m4a") }),
    ("light-see-film", |s| { light(s); filed(s); see(s, "Site, first day.mp4", "clip.mp4") }),
    ("light-see-pdf", |s| { light(s); filed(s); see(s, "Lease, Harbour Tower.pdf", "lease.pdf") }),
    ("light-see-zip", |s| { light(s); filed(s); see(s, "Papers.zip", "papers.zip") }),
    ("light-see-not", |s| { light(s); filed(s); see_here(s, "Model.skp", &[0, 1, 2, 3]) }),
    ("dark-see-runs", |s| { dark(s); filed(s); see_here(s, "Setup.exe", &[0, 1, 2, 3]) }),
    ("light-file", |s| { light(s); filed(s) }),
    ("dark-file", |s| { dark(s); filed(s) }),
    ("light-shelf", |s| { light(s); shelf(s) }),
    ("dark-shelf", |s| { dark(s); shelf(s) }),
    ("light-trash", |s| { light(s); trash(s) }),
    ("dark-trash", |s| { dark(s); trash(s); s.menu = Some(Menu::More { at: At::Key("more".into()) }) }),
    ("light-web", |s| { light(s); crate::web::open(s, &mut rune::Tx::default()) }),
    ("dark-web", |s| { dark(s); crate::web::open(s, &mut rune::Tx::default()) }),
    ("light-web-picture", |s| { light(s); pictured(s, "harbour", Width::Page, "South corner, 14 October"); crate::web::open(s, &mut rune::Tx::default()) }),
    ("light-past-now", |s| { light(s); past(s, 6) }),
    ("light-past", |s| { light(s); past(s, 3) }),
    ("dark-past", |s| { dark(s); past(s, 3) }),
    ("light-picture", |s| { light(s); pictured(s, "harbour", Width::Page, "South corner, 14 October") }),
    ("dark-picture", |s| { dark(s); pictured(s, "harbour", Width::Page, "South corner, 14 October") }),
    ("light-picture-picked", |s| { light(s); pictured(s, "harbour", Width::Page, ""); pick(s) }),
    ("dark-picture-picked", |s| { dark(s); pictured(s, "coffee", Width::Page, ""); pick(s) }),
    ("light-picture-caption", |s| {
        light(s);
        pictured(s, "stockholm", Width::Page, "");
        let id = s.doc.blocks()[2].id;
        s.doc.caret(id, 0);
    }),
    ("light-picture-wide", |s| { light(s); pictured(s, "stockholm", Width::Wide, "Gamla stan") }),
    ("light-picture-full", |s| { light(s); pictured(s, "stockholm", Width::Full, "Gamla stan"); pick(s) }),
    ("light-picture-broken", |s| { light(s); pictured(s, "README", Width::Page, "") }),
    ("dark-marked", |s| { dark(s); marked(s) }),
    ("light-marked", |s| { light(s); marked(s) }),
    ("light-link", |s| {
        light(s);
        let id = s.doc.blocks()[8].id;
        s.doc.select(Sel { anchor: Pos { id, at: 0 }, head: Pos { id, at: 6 } }, false);
        s.link = Some(crate::app::LinkBar { edit: rune::TextEdit::new("https://example.com/plan"), at: [555.0, 553.0], had_link: true, note: None, mate: None });
    }),
    // Letters from both font files in one word.
    ("light-letters", |s| {
        light(s);
        s.doc = Doc::new(vec![
            Data::new(Kind::Title, "Šetnja do Đorđa"),
            Data::new(Kind::Text, "Čaša, ćup, žaba, šuma, đak. Zażółć gęślą jaźń. Příliš žluťoučký kůň."),
            Data::new(Kind::Text, "Casa, cup, zaba, suma, dak. The same words with plain letters."),
        ]);
    }),
    ("light-add", |s| { light(s); s.menu = Some(Menu::Add { id: 1, at: At::Key("add-detail".into()), edit: crate::ui::typing("") }) }),
    ("light-tag-menu", |s| { light(s); s.menu = Some(Menu::Tag { id: 1, tag: "brief".into(), at: At::Key("tag:brief".into()) }) }),
    ("light-date", |s| { light(s); s.open_note(2); s.menu = Some(Menu::Date { id: 2, at: At::Key("date".into()), d: crate::details::dating(s, 2) }) }),
    ("dark-date", |s| { dark(s); s.open_note(2); s.menu = Some(Menu::Date { id: 2, at: At::Key("date".into()), d: crate::details::dating(s, 2) }) }),
    ("light-status", |s| { light(s); s.open_note(2); s.menu = Some(Menu::Status { id: 2, at: At::Key("status".into()) }) }),
    ("light-tag", |s| { light(s); s.go(Scope::Tag(crate::tags::fixed("planning"))) }),
    ("light-tags", |s| { light(s); tags(s) }),
    ("dark-tags", |s| { dark(s); tags(s) }),
    ("light-tag-rename", |s| {
        light(s);
        tags(s);
        let Some(Over::Tags(w)) = &mut s.over else { return };
        w.rename = Some(crate::ui::typing("site-visit"));
    }),
    ("light-themes", |s| { light(s); themes(s) }),
    ("dark-themes", |s| { dark(s); themes(s) }),
    ("light-pick", |s| {
        light(s);
        themes(s);
        let Some(Over::Themes(w)) = &mut s.over else { return };
        w.pick = Some(Pick { part: Part::Cursor, hsv: [10.0, 0.88, 0.84], hex: rune::TextEdit::new("#d63a1a") });
    }),
    ("light-look", |s| { light(s); s.menu = Some(Menu::Look) }),
    ("light-look-folder", |s| { light(s); s.menu = Some(Menu::Look); s.sizes = crate::sizes::Sizes::read("f2 18") }),
    ("dark-look", |s| { dark(s); s.menu = Some(Menu::Look) }),
    ("light-serif", |s| { light(s); s.set_prefs(|p, _| p.look.face = Face::Serif) }),
    ("light-mono", |s| { light(s); s.set_prefs(|p, _| p.look.face = Face::Mono) }),
    ("light-large-wide", |s| { light(s); s.set_prefs(|p, _| (p.look.size, p.look.wide) = (Size(20), true)) }),
    ("nord", |s| s.set_prefs(|p, _| p.choose("nord", false))),
    ("newsprint", |s| { light(s); s.set_prefs(|p, _| p.choose("newsprint", false)) }),
    ("light-cyrillic", |s| {
        light(s);
        s.doc = Doc::new(vec![Data::new(Kind::Title, "Шетња по граду"), Data::new(Kind::Text, "Љиља и Ђорђе иду у шетњу. Съешь ещё этих мягких булок.")]);
    }),
    ("dark-caret", |s| {
        dark(s);
        let id = s.doc.blocks()[5].id;
        s.doc.caret(id, 11);
    }),
];

/// The window with all tags, for someone who has a hundred.
fn tags(s: &mut App) {
    const WORDS: &[&str] = &["site-visit", "budget", "reading", "recipes", "ideas", "meeting", "travel", "health", "home", "garden", "photo", "letters"];
    for (i, w) in WORDS.iter().enumerate() {
        for h in s.notes.iter_mut().take(1 + i % 4) {
            h.tags.push((*w).into());
        }
    }
    for i in 0..85 {
        let at = i % s.notes.len();
        s.notes[at].tags.push(format!("project-{}", i + 1));
    }
    s.pins = vec!["brief".into(), "planning".into()];
    s.relist();
    s.over = Some(Over::Tags(Box::new(crate::tags::Tags { more: Some("site-visit".into()), ..Default::default() })));
}

/// A second space with two of the folders and their notes, and one note in its Inbox.
pub fn spaces(s: &mut App) -> u64 {
    let id = s.add_space(&named("Studio"));
    for f in [2, 3] {
        s.change_folder(f, |f| f.parent = None);
        s.put_in(f, Some(id));
    }
    s.folders.retain(|f| f.id != 1);
    if let Some(last) = s.notes.last().map(|h| h.id) {
        s.place(last, |h| (h.folder, h.space) = (None, Some(id)));
    }
    s.relist();
    id
}

/// Titles over the folders, one of them closed.
fn sections(s: &mut App) {
    for (name, folders) in [("Clients", &[1][..]), ("Home life", &[4, 7]), ("Later", &[])] {
        if let Some(id) = s.add_section(name, None) {
            let mut tx = rune::Tx::default();
            if !folders.is_empty() { s.put_in_section(folders, Some(id), &mut tx) }
        }
    }
    for name in ["Invoices", "Tax 2026"] {
        s.add_folder(name, None);
    }
    s.toast = None;
}

fn studio(s: &mut App) {
    light(s);
    let id = spaces(s);
    s.enter(crate::spaces::Within::Only(Some(id)));
}

/// A colour, a picture and a letter.
fn badges(s: &mut App) {
    let id = s.spaces[0].id;
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 2 22 20H2z" fill="#c2410c"/><circle cx="12" cy="14" r="3" fill="#fff"/></svg>"##;
    s.set_badge(id, &crate::badge::small(svg).expect("a picture"));
    let id = s.add_space("Harbour rowing club");
    s.set_badge(id, crate::library::COLORS[2].1);
    s.add_space("Family");
}

fn badge_menu(s: &mut App) {
    s.menu = Some(Menu::Badge { space: s.spaces[0].id, at: At::Key("space".into()) });
}

fn unspace(s: &mut App) {
    s.menu = Some(Menu::Unspace { space: s.spaces[0].id, at: At::Key("space".into()) });
}

fn switcher(s: &mut App) {
    s.menu = Some(Menu::Spaces { at: At::Key("space".into()), keys: false });
}

fn themes(s: &mut App) {
    s.over = Some(Over::Themes(Box::default()));
}

/// The search box with its answers, asked for here because pictures don't wait.
fn search(s: &mut App, words: &str) {
    let mut store = Sqlite::in_memory().expect("SQLite in memory");
    let mut notes = vec![brief()];
    notes.extend(others());
    fill(&mut store, notes);
    let (hits, total, _) = store.search(words, 30, &crate::private::Shown::all()).expect("a search");
    let mut edit = rune::TextEdit::new(words);
    edit.focused = true;
    s.find = Some(crate::find::Find { edit, seq: 0, answered: 0, hits, total, pick: 0, wait: false, trouble: None, wide: false, others: 0, drawn: Vec::new(), drawn_total: 0, drawn_others: 0 });
}

/// The same among canvases too.
fn search_drawn(s: &mut App, words: &'static str) {
    page(s, Page::Notes);
    let all = s.saver.hand().with(move |db| Ok((db.search(words, 30, &crate::private::Shown::all())?, db.search_drawn(words, 6, &crate::private::Shown::all())?)));
    let ((hits, total, _), (drawn, drawn_total, _)) = all.expect("a search");
    search(s, words);
    if let Some(f) = &mut s.find {
        (f.hits, f.total, f.drawn, f.drawn_total) = (hits, total, drawn, drawn_total);
    }
}

fn select_some(s: &mut App) {
    let b = s.doc.blocks();
    let sel = Sel { anchor: Pos { id: b[1].id, at: 34 }, head: Pos { id: b[4].id, at: 10 } };
    s.doc.select(sel, false);
}

/// A short note with a link, that two others link to.
fn linked(s: &mut App) {
    s.doc = Doc::new(vec![
        Data::new(Kind::Title, "Design brief"),
        mark(Data::new(Kind::Text, "What is left is in the Weekly review, and the talk can wait."), "Weekly review", Mark::Link(crate::links::address(2))),
    ]);
    s.mentioned = vec![2, 4];
}

/// The coffee note, with the caret in block `at`.
fn tabled(s: &mut App, at: usize) {
    let p = |s: &str| Data::new(Kind::Text, s);
    let rows = [["Setting", "Value"], ["Dose", "18 g"], ["Out", "36 g"], ["Time", "28 s"], ["Water", "93 \u{b0}C"]];
    let mut blocks = vec![Data::new(Kind::Title, "Coffee machine settings"), p("New beans, so the old numbers are useless.")];
    blocks.extend(crate::tables::table(rows.iter().map(|r| r.iter().map(|c| p(c)).collect()).collect()));
    blocks.push(p("Too sour at 24 s. Descale in February."));
    s.doc = Doc::new(blocks);
    let b = &s.doc.blocks()[at];
    let (id, end) = (b.id, b.edit.text.len());
    s.doc.caret(id, end);
}

/// Somebody to write to, with what is known of them at the top.
fn facts(s: &mut App) {
    let p = |s: &str| Data::new(Kind::Text, s);
    let rows = [["Priority", "3"], ["Website", "https://harbour-ceramics.example"], ["Contact", "Vera Novak\nTomas Reid"],
        ["Evidence", "https://reports.example/shared/8KcTwPq41ZmLxVb7RdNs#harbour-ceramics"], ["First written", "December 4, 2026"]];
    let mut blocks = vec![Data::new(Kind::Title, "Harbour Ceramics")];
    blocks.extend(crate::tables::facts(rows.iter().map(|r| r.iter().map(|c| p(c)).collect()).collect()));
    blocks.extend([Data::new(Kind::Heading, "Notes"), Data::new(Kind::Bullet(0), "Vera answers on Mondays."), Data::new(Kind::Bullet(0), "They make the blue tiles from the lobby.")]);
    s.doc = Doc::new(blocks);
    let b = &s.doc.blocks()[2];
    let (id, end) = (b.id, b.edit.text.len());
    s.doc.caret(id, end);
}

fn coded(s: &mut App) {
    s.doc = Doc::new(vec![
        Data::new(Kind::Title, "Flat sizes"),
        Data::new(Kind::Text, "The query behind the table, and the script that rounds it. The data is at https://data.example/flats."),
        Data::new(Kind::Code, "-- flats by side of the building\nSELECT side, count(*) AS flats, avg(m2)\nFROM sizes\nWHERE kind = 'flat' AND m2 > 40\nGROUP BY side;"),
        Data::new(Kind::Code, "import { readFile } from \"node:fs/promises\";\n\n// Two decimals are enough for a brochure.\nconst round = n => Math.round(n * 100) / 100;\nexport async function sizes(path) {\n  const rows = (await readFile(path, \"utf8\")).split(\"\\n\");\n  return rows.map(r => round(Number(r)));\n}"),
    ]);
}

fn sought(s: &mut App) {
    let at = |s: &App, want: &str| -> Vec<(u64, std::ops::Range<usize>)> {
        s.doc.blocks().iter().flat_map(|b| crate::words::inside(&b.edit.text, want).into_iter().map(|r| (b.id, r))).collect()
    };
    let hits = at(s, "the");
    s.seek = Some(crate::seek::Seek { edit: crate::ui::typing("the"), hits, at: 2 });
}

/// A note with one of these blocks in it.
fn inset(s: &mut App, what: &[(Id, u64)], picked: bool) {
    let look = s.prefs.clone();
    *s = work();
    s.set_prefs(|p, _| *p = look);
    s.welcome = false;
    s.add_app(Id::Canvas);
    let mut all = vec![Data::new(Kind::Title, "Where we are"), Data::new(Kind::Text, "The facade decides everything else, so that comes first. Ines moves the cards, I only look.")];
    all.extend(what.iter().map(|(app, of)| Data::new(Kind::Inset(crate::apps::inset::Inset { app: *app, of: *of }), "")));
    all.push(Data::new(Kind::Text, "Anything that waits longer than two weeks goes back to the client."));
    s.doc = Doc::new(all);
    crate::apps::canvas::ask(s);
    came(s);
    if picked {
        s.picked = Some(s.doc.blocks()[2].id);
    }
    reads(s);
}

/// A window with one of the files that are beside the tests.
fn see(s: &mut App, name: &str, file: &str) {
    let b = std::fs::read(format!("{DATA}files/{file}")).unwrap_or_default();
    see_here(s, name, &b);
}

fn see_here(s: &mut App, name: &str, bytes: &[u8]) {
    crate::see::show(s, name, bytes.to_vec());
}

fn see_sheet(s: &mut App) {
    let mut all = "Flat,Floor,Size,Rent,Free from,Notes\n".to_owned();
    for i in 1..=60 {
        all += &format!("{}{},{},{}.5,\"{}\",2027-{:02}-01,{}\n", ["A", "B", "C"][i % 3], i, i / 6 + 1, 38 + i * 7 % 60, 900 + i * 37 % 900, i % 12 + 1, ["", "\"Faces the harbour, with a balcony of four metres\"", "", "Needs a new kitchen"][i % 4]);
    }
    see_here(s, "Flat sizes.csv", all.as_bytes());
}

/// Pages with lines where words would be.
pub struct Print(pub usize);

impl crate::see::pages::Paper for Print {
    fn count(&self) -> usize {
        self.0
    }

    fn draw(&self, i: usize, side: u32) -> Option<(u32, u32, Vec<u8>)> {
        let (h, w) = (side, side * 100 / 141);
        let k = f64::from(w) / 600.0;
        let mut b = vec![255; (w * h * 4) as usize];
        let mut bar = |x: f64, y: f64, bw: f64, bh: f64, c: u8| for y in (y * k) as u32..(((y + bh) * k) as u32).min(h) {
            for x in (x * k) as u32..(((x + bw) * k) as u32).min(w) { b[((y * w + x) * 4) as usize..][..3].fill(c) }
        };
        bar(60.0, 60.0, 180.0 + 40.0 * (i % 4) as f64, 16.0, 40);
        for l in 0..38 {
            if l % 9 != 8 { bar(60.0, 104.0 + 17.0 * f64::from(l), if l % 9 == 7 { 210.0 } else { 430.0 + f64::from((l * 37 + i as u32) % 50) }, 5.0, 150) }
        }
        Some((w, h, b))
    }
}

fn filed(s: &mut App) {
    use crate::files::{Att, End};
    let file = |n, name, size, end| Data::new(Kind::File(Att { file: n, size, end: End::new(end).unwrap_or_default() }), name);
    s.doc = Doc::new(vec![
        Data::new(Kind::Title, "Permit"),
        Data::new(Kind::Text, "Everything the city has asked for so far."),
        file(1, "Planning application, second round", 2_430_000, "pdf"),
        file(2, "Flat sizes", 48_200, "xlsx"),
        Data::new(Kind::Text, "The call with the traffic consultant is worth hearing again before Friday."),
        file(3, "Call with the consultant", 18_900_000, "m4a"),
    ]);
    s.picked = Some(s.doc.blocks()[3].id);
}

/// Two notes in the Trash, one of them for some time.
fn trash(s: &mut App) {
    let now = when::now();
    for (id, days) in [(3, 2), (6, 21)] {
        s.place(id, |h| h.trashed = Some(now - days * 86_400));
    }
    s.go(Scope::Trash);
    s.open_note(3);
}

/// Writing on its way into Studio, between the two folders there.
fn shelf(s: &mut App) {
    let id = |n: &str| s.folders.iter().find(|f| f.name == n).map(|f| f.id);
    let (Some(writing), studio, tower) = (id("Writing"), id("Studio"), id("Harbour Tower")) else { return };
    s.gap = Some(crate::shelf::Gap { space: None, parent: studio, after: tower, under: tower, depth: 1 });
    s.hand = Some(crate::drag::Hand { what: crate::drag::What::Folder(writing), from: [0.0; 2], grab: None, time: None, words: "Writing".into(), at: [96.0, 222.0], still: false, finger: None, rolled: 0.0, turned: 0.0, dx: 16.0, down: false });
}

/// Version `at` of six, with something new in it.
fn past(s: &mut App, at: usize) {
    let now = when::now();
    crate::past::came(s, s.open.as_ref().map_or(0, |h| h.id), (1..=6).rev().map(|i| now - i * 90_000).collect(), &mut rune::Tx::default());
    crate::past::look(s, at);
}

/// Where they are. What people download has no pictures of ours, and shouldn't name the folders of the computer it was built on.
const DATA: &str = if cfg!(any(debug_assertions, feature = "tooling")) { concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/") } else { "" };

/// One of the sample photographs, which are beside the tests and not in the app.
pub fn photo(name: &str) -> Vec<u8> {
    std::fs::read(format!("{DATA}pictures/{name}.jpg")).unwrap_or_else(|_| b"not a picture".to_vec())
}

fn pictured(s: &mut App, name: &str, width: Width, caption: &str) {
    pictured_as(s, 77, name, width, caption);
}

/// Only 77 is on this device.
fn pictured_as(s: &mut App, file: u64, name: &str, width: Width, caption: &str) {
    let mut blocks = brief();
    let (w, h) = if name == "harbour" { (1400, 776) } else { (1400, 738) };
    s.saver.write(Write::File(77, photo(name).into()));
    blocks.insert(2, Data::new(Kind::Picture(Pic { file, w, h, width }), caption));
    s.doc = Doc::new(blocks);
    if let Some(h) = s.notes.iter_mut().find(|h| h.id == 1) {
        h.picture = Some(file);
    }
}

fn pick(s: &mut App) {
    s.picked = Some(s.doc.blocks()[2].id);
}

/// Highlighted words, and others selected.
fn marked(s: &mut App) {
    let id = s.doc.blocks()[1].id;
    let sel = |a, b| Sel { anchor: Pos { id, at: a }, head: Pos { id, at: b } };
    s.doc.select(sel(57, 81), false);
    s.doc.toggle_mark(crate::doc::highlight(), 0.0);
    s.doc.select(sel(0, 32), false);
    s.hang_stale = true;
}

fn blank(s: &mut App) {
    s.doc = Doc::new(vec![Data::new(Kind::Title, ""), Data::new(Kind::Text, "")]);
    let id = s.doc.blocks()[0].id;
    s.doc.caret(id, 0);
}

/// Two calendars from elsewhere, with a week as people have it.
fn others_calendars(s: &mut App) {
    let today = when::today(s.offset);
    let at = |d: i64, t: &str| { let (y, m, day) = when::date(today + d); format!("{y:04}{m:02}{day:02}T{t}00") };
    let on = |d: i64| at(d, "0000")[..8].to_owned();
    let event = |n: u32, from: String, to: String, words: &str| format!("BEGIN:VEVENT\r\nUID:{n}\r\n{from}\r\n{to}\r\n{words}\r\nEND:VEVENT\r\n");
    let timed = |n: u32, d: i64, a: &str, b: &str, words: &str| event(n, format!("DTSTART:{}", at(d, a)), format!("DTEND:{}", at(d, b)), words);
    let work = [
        // A Tuesday.
        timed(1, -20 - (when::weekday(today) as i64), "0915", "0930", "SUMMARY:Stand-up\r\nRRULE:FREQ=WEEKLY"),
        timed(2, 2, "1400", "1530", "SUMMARY:Site visit with Marta\r\nLOCATION:14 Harbour Street\r\nATTENDEE;CN=Marta Kowal:mailto:marta@example.com\r\nATTENDEE;CN=Jonas Weber:mailto:jonas@example.com\r\nURL:https://meet.google.com/abc-defg-hij"),
        timed(3, 9, "1100", "1200", "SUMMARY:Budget"),
        timed(4, -6, "1600", "1700", "SUMMARY:Interview"),
    ].concat();
    let home = [
        event(5, format!("DTSTART;VALUE=DATE:{}", on(5)), format!("DTEND;VALUE=DATE:{}", on(8)), "SUMMARY:Lisbon"),
        timed(6, 1, "1900", "2200", "SUMMARY:Dinner at Ana\u{2019}s"),
        timed(7, -11, "0800", "0845", "SUMMARY:Dentist"),
    ].concat();
    for (id, name, color, body) in [(71, "Work", 9, work), (72, "Home", 6, home)] {
        let kept = outside::Kept { id, name: name.into(), url: "https://example.com/x.ics".into(), color: crate::library::COLORS[color % crate::library::COLORS.len()].1.into(), ..outside::Kept::default() };
        outside::show(s, kept, format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{body}END:VCALENDAR\r\n").as_bytes());
    }
}

/// Plugins of ours, with something in them, that may do what they want.
fn plugs(s: &mut App, which: &[&str]) {
    let today = i64::from(s.wall().day());
    let on = |d: i64| { let (y, m, d) = when::date(d); format!("{y:04}-{m:02}-{d:02}") };
    let keep = |s: &mut App, id: &str, key: &str, value: String| s.plugs.kept(id).lock().unwrap().put(Own { id: crate::doc::new_id(), plugin: id.into(), key: key.into(), value, at: 1 });
    for w in which {
        let id = format!("{w}.sandstone");
        let (f, a) = plug::ours(&id).unwrap();
        let wants = a.wants.iter().map(|w| w.0.clone()).collect();
        plug::add(s, a, f.into(), plug::From::Us, wants, vec![Spot::Space(None)], None);
        match *w {
            "habits" => {
                for (i, (name, icon, color, week, times)) in [("Read for ten minutes", "book", "green", 7, 1), ("Walk outside", "running", "blue", 7, 1), ("Write three lines", "feather", "orange", 7, 1), ("No phone after ten", "moon", "violet", 7, 1), ("Drink water", "droplet", "aqua", 7, 8), ("Climb", "dumbbell", "pink", 2, 1)].iter().enumerate() {
                    keep(s, &id, &format!("habit/h{i}"), format!(r#"{{"name":"{name}","icon":"{icon}","color":"{color}","week":{week},"times":{times},"place":{i}}}"#));
                }
                // It got better with time, with a week away in between.
                for d in 0..300i64 {
                    let done: Vec<String> = (0..6i64).filter(|h| {
                        let n = (d * 7919 + h * 104_729 + d * d * 31 + d * h * 17) % 100;
                        match h {
                            _ if (118..126).contains(&d) || d > 300 - h * 38 => false,
                            1 => d < 40 || n < 80,
                            5 => matches!(when::weekday(today - d), 1 | 4) && (d < 25 || n < 75),
                            _ if d == 0 => *h == 0,
                            _ => n < 92 - d / 7 - h * 5,
                        }
                    }).map(|h| format!("\"h{h}\"")).collect();
                    if !done.is_empty() { keep(s, &id, &format!("day/{}", on(today - d)), format!("[{}]", done.join(","))) }
                }
                keep(s, &id, &format!("count/{}", on(today)), r#"{"h4":5}"#.into());
            }
            "focus" => {
                const ON: [&str; 5] = ["Facade drawings", "Talk for March", "Emails", "Reading", "Tender for the canal houses"];
                for d in 0..14i64 {
                    // Less at the weekend, and today isn't over.
                    let rounds = if d == 0 { 3 } else if when::weekday(today - d) > 4 { d % 3 } else { 3 + (d * 5 + 2) % 4 - d / 7 };
                    let (mut at, mut all) = (8 * 60 + 10 + d * 13 % 50, 0);
                    let did: Vec<String> = (0..rounds).map(|i| {
                        let long = [25, 45, 25, 25, 45][((d + i) % 5) as usize];
                        let one = format!(r#"{{"on":"{}","at":{at},"long":{long},"whole":true}}"#, ON[((d * 2 + i * i) % 5) as usize]);
                        at += long + 5 + (d + i) % 3 * 5;
                        all += long;
                        one
                    }).collect();
                    if all > 0 { keep(s, &id, &format!("day/{}", on(today - d)), all.to_string()); keep(s, &id, &format!("log/{}", on(today - d)), format!("[{}]", did.join(","))) }
                }
            }
            "rates" => {
                let days: Vec<String> = (0..64i64).rev().map(|d| {
                    let up = (d as f64 / 9.0).sin() * 0.012 - d as f64 * 0.0004;
                    format!(r#"["{}",[1,{:.4},{:.4},0.94,{:.2},1.61,1.77,10.98,11.6,7.46,4.24,24.3]]"#, on(today - 1 - d * 7 / 5), 1.17 + up, 0.87 - up / 2.0, 182.0 + up * 90.0)
                }).collect();
                keep(s, &id, "rates", format!(r#"{{"asked":"{}","days":[{}]}}"#, on(today), days.join(",")));
            }
            _ => {}
        }
    }
}

/// The page of one of ours.
fn plug_page(s: &mut App, which: &str) {
    page(s, Page::Plug(plug::num(&format!("{which}.sandstone"))));
    plugs(s, &[which]);
}

/// The clock of Focus runs, since so many minutes.
fn focusing(s: &mut App, how: &str, since: i64) {
    let value = format!(r#"{{"from":{},{how}}}"#, s.wall().at - since * 60 - 12);
    s.plugs.kept("focus.sandstone").lock().unwrap().put(Own { id: crate::doc::new_id(), plugin: "focus.sandstone".into(), key: "now".into(), value, at: 1 });
}

/// The same with three others on it, one of whom Ana may follow.
#[cfg(feature = "tooling")]
fn plug_stage_people(s: &mut App, follow: bool) {
    canvas(s, 900, |_| {});
    together(s);
    remark(s, 80, 900, 3, 40, None, &[("thing", "5"), ("words", "The darker bronze")], "The sample outside looks lighter. Can we see it wet?");
    for (by, on) in [(2, vec![9]), (3, vec![]), (4, vec![])] { crate::beside::pretend(s, by, None, on) }
    crate::beside::pretend_at(s, 900, 2, [430.0, 250.0], Vec::new(), follow);
    crate::beside::pretend_at(s, 900, 3, [120.0, 420.0], Vec::new(), false);
    let line = (0..40).map(|i| [640.0 + i as f32 * 5.0, 480.0 + (i as f32 / 5.0).sin() * 24.0]).collect();
    crate::beside::pretend_at(s, 900, 4, [835.0, 504.0], line, false);
    crate::remarks::again(s);
}

/// A note with blocks of plugins, and one that isn't here.
fn plug_note(s: &mut App, which: &[&str]) {
    plugs(s, which);
    let mut all = vec![Data::new(Kind::Title, "A good week"), Data::new(Kind::Text, "Small things, every day. The rest follows.")];
    all.extend(which.iter().map(|w| Data::new(Kind::Plug, format!("{w}.sandstone"))));
    all.push(Data::new(Kind::Plug, "plants.ana"));
    all.push(Data::new(Kind::Text, ""));
    s.doc = Doc::new(all);
}

fn plug_offer(s: &mut App, about: &str, from: plug::From) {
    page(s, Page::Apps);
    let a = plug::about::About::read(about).unwrap();
    s.over = Some(Over::Plug(Box::new(plug::window::Win::fresh(s, a, Vec::new().into(), from, None))));
}

/// A note that was opened from the page of an app.
fn way(s: &mut App, from: Page) {
    page(s, from);
    s.read_note(1, &mut Tx::default());
}

/// Everybody, with something in the search over them.
/// Somebody with things to do, looked up from People.
fn mate(s: &mut App, who: i64) {
    vendors(s);
    let (now, today) = (when::now(), i64::from(s.wall().day()));
    let folder = s.folders.iter().find(|f| f.name == "Mila and Jonas").map(|f| f.id);
    let mut some: Vec<u64> = s.notes.iter().filter(|h| h.folder == folder && h.card.is_none() && h.trashed.is_none()).map(|h| h.id).collect();
    some.sort_unstable();
    for (id, day) in some.into_iter().zip([today + 2, today + 9]) {
        s.place(id, |h| { h.people = vec![crate::store::Given { who: 4, by: 1, at: now - 600 }]; h.date = Some(when::Date { day, minute: Some(10 * 60) }) });
    }
    let mut plan = crate::plan::Plan::NONE;
    plan.give(4, true);
    let late = crate::plan::Plan { day: Some(s.wall().day() - 2), ..plan };
    let rows = [Data::new(Kind::Title, "Before the day"), Data::new(Kind::Todo { level: 0, done: false, plan: late }, "Ask the barn for the gate code"), Data::new(Kind::Todo { level: 0, done: false, plan }, "Fold the napkins")];
    let head = Head { id: 990, title: "Before the day".into(), created: now, edited: now, folder, space: s.folders.iter().find(|f| Some(f.id) == folder).and_then(|f| f.space), ..Head::default() };
    s.notes.insert(0, head.clone());
    s.saver.save(crate::store::Save { head, changes: crate::doc::Changes { written: rows.into_iter().enumerate().map(|(i, d)| (d, i as f64)).collect(), removed: Vec::new() } });
    s.ask_tasks();
    s.visit(Page::One(Id::People), &mut Tx::default());
    crate::mate::open(s, who, &mut Tx::default());
}

fn people_with(s: &mut App, words: &str) {
    vendors(s);
    s.visit(Page::One(Id::People), &mut Tx::default());
    if let Some(p) = s.plugs.of("people.sandstone") { p.sets.insert("find".into(), words.into()); }
}

const CARDS: &str = r##"{"id":"cards.ana","name":"Thank you cards","version":"1.0.0","kit":1,"by":"Ana Costa","site":"https://cards.example.com","about":"Print a card for everybody who helped on the day.","icon":"heart","color":"#a34a5e","page":true,
    "wants":{"people":"read"},"why":{"people":"To put their name on it"}}"##;

const PLANTS: &str = r##"{"id":"plants.ana","name":"Plants","version":"1.4.0","kit":1,"by":"Ana Costa","site":"https://plants.example.com","about":"Know when each of your plants wants water.","icon":"leaf","color":"#4a8f3c","page":true,"block":"Plants",
    "wants":{"notes":"change","calendars":"read","reminders":true,"web":["api.plants.example.com"]},"why":{"notes":"To keep a page for each plant","calendars":"To see when nobody is home to water them","reminders":"To tell you when one is dry","web":"To look up how much light it likes"}}"##;

/// A note with these ready dashboards in it.
fn dashes(s: &mut App, which: &[&str]) {
    let mut all = vec![Data::new(Kind::Title, "How it is going"), Data::new(Kind::Text, "Everything in one place, so that nobody has to open five tabs on Monday.")];
    for k in which {
        let at = gallery::STARTS.iter().find(|x| x.key == *k).unwrap();
        if matches!(*k, "habit") {
            all.extend(crate::clip::from_text("| Day | Minutes |\n|---|---|\n| 2026-12-19 | 20 |\n| 2026-12-20 | 35 |\n| 2026-12-21 | 30 |\n| 2026-12-22 | 45 |\n| 2026-12-23 | 40 |"));
        }
        all.push(Data::new(Kind::Dash, at.source));
    }
    all.push(Data::new(Kind::Text, ""));
    s.doc = Doc::new(all);
}

fn dash_at(s: &App, n: usize) -> u64 {
    s.doc.blocks().iter().filter(|b| b.kind == Kind::Dash).nth(n).map_or(0, |b| b.id)
}

/// Everything that can stand between somebody and their numbers.
fn stops(s: &mut App) {
    let (a, b) = (dash_at(s, 0), dash_at(s, 1));
    feed::pretend(s, a, "usd", 7000, Ok(gallery::made_up("money", "usd")));
    feed::pretend(s, a, "usd", 0, Err(Stop::Wrong("api.frankfurter.dev can\u{2019}t be reached.".into())));
    feed::pretend(s, a, "gbp", 0, Err(Stop::SignIn));
    feed::pretend(s, b, "repo", 0, Err(Stop::Key { had: true }));
}

fn win(s: &mut App, w: Win) {
    s.over = Some(crate::over::Over::Dash(Box::new(w)));
}

fn tools() -> Vec<Tool> {
    let t = |title: &str, about: &str, reads| Tool { name: title.to_lowercase().replace(' ', "_"), title: title.into(), about: about.into(), reads, takes: Vec::new() };
    vec![t("Campaign statistics", "How many emails were sent, opened, answered and returned, for each campaign and each day of a time that you choose.", true), t("Accounts", "The mailboxes that send, with their health.", true), t("Pause campaign", "Stops a campaign until it is started again.", false)]
}

fn vaults() -> Vec<crate::bring::vaults::Vault> {
    [("Studio", "Documents"), ("Recipes and other things that I never sorted", "iCloud"), ("Diary", "Documents / Private")].map(|(name, place)| crate::bring::vaults::Vault { name: name.into(), path: format!("/home/me/{name}").into(), place: place.into() }).into()
}

fn new_event(s: &mut App) {
    let day = when::today(s.offset);
    let whose = crate::apps::calendar::Whose::Plug(plug::num("calendar.sandstone"), None);
    s.menu = Some(Menu::Name { what: crate::popup::Naming::Event { day, whose, hour: None }, at: At::Key(format!("day{day}")), edit: crate::ui::typing("") });
}
