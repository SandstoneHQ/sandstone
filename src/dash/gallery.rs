//! Dashboards to start from, a first one made out of whatever a service sends, and what an AI has to know to write one.

use super::board;
use super::run::{V, human, is_day};

pub struct Start {
    pub key: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub source: &'static str,
    /// It works as it is. The others show made-up numbers until somebody puts their own place in.
    pub live: bool,
    /// Where the made-up numbers really come from: whose they are, and what to put in place of each.
    pub real: Option<(&'static str, &'static [(&'static str, &'static str)])>,
}

/// Said in a dashboard whose numbers are not real, and shown with it.
pub const MADE_UP: &str = "// Made-up numbers";

/// What stands in place of the made-up numbers of this one, if it is one of ours.
pub fn real(p: &board::Plan) -> Option<(&'static str, &'static [(&'static str, &'static str)])> {
    STARTS.iter().filter_map(|s| s.real).find(|r| r.1.iter().all(|(n, _)| p.asks.iter().any(|a| a.name == *n && matches!(a.of, board::Of::Is(_)))))
}

pub static STARTS: [Start; 12] = [
    Start { key: "email", name: "Cold email", about: "Sent, replied and bounced, by day and by campaign, from Smartlead", live: false, real: Some(("Smartlead", &[("latest", "from latest \"Smartlead\" { get https://server.smartlead.ai/api/v1/analytics/day-wise-overall-stats?start_date={date(0)}&end_date={date(0)}&timezone={zone()} }"), ("days", "from days \"Smartlead by day\" { get https://server.smartlead.ai/api/v1/analytics/day-wise-overall-stats?start_date={date(-13)}&end_date={date(0)}&timezone={zone()} }"), ("total", "from total \"Smartlead in 30 days\" { get https://server.smartlead.ai/api/v1/analytics/overall-stats-v2?start_date={date(-29)}&end_date={date(0)}&timezone={zone()} }"), ("campaigns", "from campaigns \"Smartlead campaigns\" { get https://server.smartlead.ai/api/v1/analytics/campaign/overall-stats?start_date={date(-29)}&end_date={date(0)}&timezone={zone()} }")])), source: include_str!("starts/email.dash") },
    Start { key: "sales", name: "Subscriptions", about: "Monthly income, customers and orders from Polar", live: false, real: Some(("Polar", &[("polar", "from polar \"Polar\" { get https://api.polar.sh/v1/metrics/?start_date={date(-30)}&end_date={date(0)}&interval=day }")])), source: include_str!("starts/sales.dash") },
    Start { key: "resend", name: "Emails sent", about: "What happened to your last emails from Resend", live: false, real: Some(("Resend", &[("resend", "from resend \"Resend\" { get https://api.resend.com/emails?limit=100 }")])), source: include_str!("starts/resend.dash") },
    Start { key: "site", name: "Website", about: "Visitors by day and where they came from", live: false, real: Some(("Plausible", &[("days", "from days \"Plausible\" { get https://plausible.io/api/v1/stats/timeseries?site_id=example.com&period=30d&metrics=visitors,pageviews }"), ("places", "from places \"Plausible sources\" { get https://plausible.io/api/v1/stats/breakdown?site_id=example.com&period=30d&property=visit:source&metrics=visitors }")])), source: include_str!("starts/site.dash") },
    Start { key: "project", name: "Project", about: "How far it is, what is late and what is next, from your own tasks", live: true, real: None, source: include_str!("starts/project.dash") },
    Start { key: "board", name: "Pipeline", about: "The notes on a board, counted by status", live: true, real: None, source: include_str!("starts/board.dash") },
    Start { key: "habit", name: "Habits", about: "Days in a row, from a table in the same note", live: true, real: None, source: include_str!("starts/habit.dash") },
    Start { key: "budget", name: "Budget", about: "Where the money goes, from a table in the same note", live: true, real: None, source: include_str!("starts/budget.dash") },
    Start { key: "money", name: "Exchange rates", about: "The euro in dollars and pounds, without a key", live: true, real: None, source: include_str!("starts/money.dash") },
    Start { key: "github", name: "GitHub project", about: "Stars, forks and open issues of a public project", live: true, real: None, source: include_str!("starts/github.dash") },
    Start { key: "sheet", name: "Google Sheet", about: "A chart of a sheet that is published as CSV", live: false, real: None, source: include_str!("starts/sheet.dash") },
    Start { key: "own", name: "Your own drawing", about: "Lines, circles and words, put where you want them", live: true, real: None, source: include_str!("starts/own.dash") },
];

/// What somebody gives to an AI, so that it writes dashboards that work.
pub const GUIDE: &str = include_str!("../../docs/dashboards.md");

/// A name as it is written in the language: `a.b`, or `a["b c"]` where it isn't one word.
fn path(of: &str, name: &str) -> String {
    let ok = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok { if of.is_empty() { name.to_owned() } else { format!("{of}.{name}") } } else { format!("{}[\"{}\"]", if of.is_empty() { "it" } else { of }, name.replace('"', "\\\"")) }
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace(['{', '}'], ""))
}

/// The lists of rows in it, with the way to each, the nearest first.
fn lists(at: &str, v: &V, deep: usize, out: &mut Vec<(String, V)>) {
    match v {
        V::List(a) if a.iter().any(|x| matches!(x, V::Map(_))) => out.push((at.to_owned(), v.clone())),
        V::List(a) if a.len() > 1 && a.iter().all(|x| matches!(x, V::Num(_))) => out.push((at.to_owned(), v.clone())),
        V::Map(m) if deep > 0 => m.iter().for_each(|(k, v)| lists(&path(at, k), v, deep - 1, out)),
        _ => {}
    }
}

fn is_id(k: &str) -> bool {
    let k = k.to_lowercase();
    k == "id" || k.ends_with("_id") || k.ends_with("id") && k.len() > 3 && !k.ends_with("paid") || k == "uuid" || k.contains("zip") || k == "year"
}

fn says_when(k: &str, v: &V) -> bool {
    let k = k.to_lowercase();
    match v { V::Text(s) => is_day(s), V::Num(n) => *n > 1e9 && *n < 1e14 && ["time", "date", "day", "at", "week"].iter().any(|w| k.ends_with(w)), _ => false }
}

/// The tiles that fit what came: numbers for what is one, a chart for days, a pie for a few kinds, and the rows.
pub fn tiles(name: &str, v: &V) -> String {
    let mut out = String::new();
    fn numbers(at: &str, v: &V, deep: usize, out: &mut Vec<(String, String)>) {
        if let V::Map(m) = v {
            for (k, v) in m.iter() {
                if matches!(v, V::Num(_)) && !is_id(k) && !says_when(k, v) { out.push((k.clone(), path(at, k))) } else if deep > 0 { numbers(&path(at, k), v, deep - 1, out) }
            }
        }
    }
    let mut ones = Vec::new();
    numbers(name, v, 1, &mut ones);
    for (k, p) in ones.iter().take(4) { out += &format!("  number {} {{ show {p} }}\n", quoted(&human(k))) }
    let mut all = Vec::new();
    lists(name, v, 3, &mut all);
    for (n, (at, v)) in all.iter().take(2).enumerate() {
        let rows = v.list();
        let title = human(at.rsplit(['.', '"']).find(|x| !x.is_empty() && *x != "]").unwrap_or(name));
        let Some(V::Map(first)) = rows.iter().find(|r| matches!(r, V::Map(_))) else {
            out += &format!("  line {} {{ rows {at}; y it }}\n", quoted(&title));
            continue;
        };
        let nums: Vec<&str> = first.iter().filter(|(k, v)| matches!(v, V::Num(_)) && !is_id(k) && !says_when(k, v)).map(|x| x.0.as_str()).take(3).collect();
        let time = first.iter().find(|(k, v)| says_when(k, v)).map(|x| x.0.as_str());
        if ones.is_empty() && n == 0 {
            out += &format!("  number {} {{ show count({at}) }}\n", quoted(&title));
            for k in nums.iter().take(3) { out += &format!("  number {} {{ show sum({at}, {}) }}\n", quoted(&human(k)), path("", k)) }
        }
        if let Some(t) = time.filter(|_| !nums.is_empty() && rows.len() > 1) {
            let ys: Vec<String> = nums.iter().map(|k| path("", k)).collect();
            // The oldest first, as time goes.
            let up = |r: &V| r.words_at(t);
            let turned = rows.first().zip(rows.last()).is_some_and(|(a, b)| up(a) > up(b));
            out += &format!("  line {} {{\n    rows {}\n    x {}\n    y {}\n  }}\n", quoted(&title), if turned { format!("reverse({at})") } else { at.clone() }, path("", t), ys.join(", "));
        }
        let few = first.iter().filter(|(k, v)| matches!(v, V::Text(_)) && !is_id(k) && !says_when(k, v)).find_map(|(k, _)| {
            let mut have: Vec<String> = rows.iter().map(|r| r.words_at(k)).collect();
            have.sort();
            have.dedup();
            ((2..=6).contains(&have.len()) && rows.len() >= have.len() * 2).then_some(k)
        });
        if let Some(k) = few { out += &format!("  pie {} {{ rows group({at}, {}); by name; show count }}\n", quoted(&format!("By {}", human(k).to_lowercase())), path("", k)) }
        let cols: Vec<&str> = first.iter().filter(|(k, v)| !matches!(v, V::List(_) | V::Map(_) | V::Nil) && !is_id(k)).map(|x| x.0.as_str()).take(5).collect();
        if !cols.is_empty() {
            let lines: Vec<String> = cols.iter().map(|k| format!("    column {} {}\n", quoted(&human(k)), path("", k))).collect();
            out += &format!("  table {} {{\n    rows {at}\n    most 10\n{}  }}\n", quoted(&title), lines.concat());
        }
    }
    if out.is_empty() { out = format!("  note {}\n", quoted("It answered, but there are no numbers or rows in it.")) }
    out
}

/// A whole dashboard for a place, whose lines are `from`.
pub fn draft(title: &str, from: &str, name: &str, v: &V) -> String {
    format!("dashboard {} {{\n  refresh 15m\n{from}\n{}}}", quoted(title), tiles(name, v))
}

/// The same without numbers yet.
pub fn empty(title: &str, from: &str) -> String {
    format!("dashboard {} {{\n  refresh 15m\n{from}}}", quoted(title))
}

/// What a place is called in the language, from its address.
pub fn name_of(url: &str) -> String {
    let h = board::host(url);
    let all: Vec<&str> = h.split(['.', ':']).filter(|p| !p.is_empty()).collect();
    // api.resend.com is resend.
    let w = if all.len() >= 2 { all[all.len() - 2] } else { all.first().copied().unwrap_or("data") };
    let w: String = w.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
    if w.is_empty() || !w.starts_with(|c: char| c.is_ascii_alphabetic()) || super::tiles::NAMES.contains(&w.as_str()) { "data".into() } else { w }
}

/// What is in some data without any of it: the names, and what kind of thing each is.
pub fn shape(v: &V, deep: usize) -> String {
    match v {
        V::Nil | V::Fn(_) => "nothing".into(),
        V::Bool(_) => "yes or no".into(),
        V::Num(_) => "number".into(),
        V::Text(s) => if is_day(s) { "date".into() } else { "text".into() },
        V::List(a) => match a.first() { Some(x) if deep > 0 => format!("[{}, \u{2026}]", shape(x, deep - 1)), Some(_) => "[\u{2026}]".into(), None => "[]".into() },
        V::Map(_) if deep == 0 => "{\u{2026}}".into(),
        V::Map(m) => format!("{{ {} }}", m.iter().take(60).map(|(k, v)| format!("{k}: {}", shape(v, deep - 1))).collect::<Vec<_>>().join(", ")),
    }
}

/// Everything an AI needs to go on with one: the language, what is there, and what the services answer.
pub fn brief(source: &str, answers: &[(String, V)]) -> String {
    let mut out = GUIDE.trim_end().to_owned();
    if !source.trim().is_empty() { out += &format!("\n\n# The dashboard I have now\n\n```dashboard\n{}\n```", source.trim()) }
    let known: Vec<String> = answers.iter().filter(|a| !matches!(a.1, V::Nil)).map(|(n, v)| format!("- {n}: {}", shape(v, 5))).collect();
    if !known.is_empty() { out += &format!("\n\n# What comes back, without the values\n\n{}", known.join("\n")) }
    out + "\n\n# What I want to see\n\n"
}

/// Numbers for the small look at one that has none of its own.
pub fn made_up(key: &str, name: &str) -> V {
    let j = match (key, name) {
        ("project", _) => r#"[{"text":"Send the facade sample","done":true,"date":"2026-12-20","late":false,"note":"Design brief","link":""},{"text":"Call the traffic consultant","done":false,"date":"2026-12-29","late":false,"note":"Parking","link":""},{"text":"Choose the window supplier","done":false,"date":"2026-12-22","late":true,"note":"Design brief","link":""},{"text":"Book the city","done":true,"date":null,"late":false,"note":"Parking","link":""},{"text":"Order full-size pieces","done":true,"date":null,"late":false,"note":"Design brief","link":""},{"text":"Draw the stair","done":false,"date":"2027-01-08","late":false,"note":"Stairs","link":""}]"#,
        ("board", _) => r#"[{"title":"Studio Nord","status":"New","edited":"2026-12-27","created":"2026-12-27","link":""},{"title":"Haus 12","status":"New","edited":"2026-12-26","created":"2026-12-24","link":""},{"title":"Atelier Lind","status":"Talking","edited":"2026-12-12","created":"2026-11-24","link":""},{"title":"Mara Voss","status":"Talking","edited":"2026-12-20","created":"2026-12-01","link":""},{"title":"Office Kern","status":"Talking","edited":"2026-12-22","created":"2026-12-03","link":""},{"title":"Leo and sons","status":"Won","edited":"2026-12-23","created":"2026-11-03","link":""}]"#,
        ("habit", _) => r#"[{"Day":"2026-12-20","Minutes":20},{"Day":"2026-12-21","Minutes":35},{"Day":"2026-12-22","Minutes":30},{"Day":"2026-12-23","Minutes":45},{"Day":"2026-12-24","Minutes":40},{"Day":"2026-12-25","Minutes":60}]"#,
        ("budget", _) => r#"[{"What":"Rent","Cost":1200},{"What":"Food","Cost":430},{"What":"Trains","Cost":160},{"What":"Books","Cost":75},{"What":"Coffee","Cost":62}]"#,
        ("money", "usd") => r#"[{"date":"2026-12-18","rate":1.0711},{"date":"2026-12-21","rate":1.0706},{"date":"2026-12-22","rate":1.069},{"date":"2026-12-23","rate":1.0678},{"date":"2026-12-24","rate":1.0699}]"#,
        ("money", _) => r#"[{"date":"2026-12-18","rate":0.861},{"date":"2026-12-21","rate":0.864},{"date":"2026-12-22","rate":0.862},{"date":"2026-12-23","rate":0.859},{"date":"2026-12-24","rate":0.8605}]"#,
        ("github", _) => r#"{"full_name":"rust-lang/rust","description":"Empowering everyone to build reliable and efficient software.","stargazers_count":98000,"forks_count":12700,"open_issues_count":9900}"#,
        _ => "null",
    };
    rune_json::parse_owned(j).map(|v| V::of(&v)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> V {
        V::of(&rune_json::parse_owned(s).unwrap())
    }

    #[test]
    fn every_ready_dashboard_is_right() {
        for s in &STARTS {
            let p = board::plan(s.source).unwrap_or_else(|e| panic!("{}: line {}: {}", s.key, e.line(s.source), e.why));
            assert!(!p.title.is_empty(), "{}", s.key);
            // What isn't live shows its numbers at once.
            let data: Vec<V> = p.asks.iter().map(|a| if let board::Of::Is(v) = &a.of { v.clone() } else { made_up(s.key, &a.name) }).collect();
            for w in [320.0, 640.0, 760.0] {
                let d = p.draw(w, &data, false, 20_000);
                assert!(d.wrong.is_empty() && !d.body.is_empty(), "{}: {:?}", s.key, d.wrong);
            }
        }
    }

    #[test]
    fn made_up_numbers_give_way_to_real_ones() {
        for s in STARTS.iter().filter(|s| s.source.contains(MADE_UP)) {
            assert!(!s.live || s.key == "own", "{} says it is live", s.key);
            let p = board::plan(s.source).unwrap();
            assert_eq!(real(&p).map(|r| r.0), s.real.map(|r| r.0), "{}", s.key);
            let Some((_, put)) = s.real else { continue };
            let mut now = s.source.to_owned();
            let mut asks: Vec<_> = p.asks.iter().collect();
            asks.sort_by_key(|a| std::cmp::Reverse(a.at));
            for a in asks { if let Some(x) = put.iter().find(|x| x.0 == a.name) { now.replace_range(a.at..a.to, x.1) } }
            let p = board::plan(&now).unwrap_or_else(|e| panic!("{}\n{now}", e.why));
            assert!(p.asks.iter().all(|a| a.of.url().is_some()), "{now}");
        }
    }

    #[test]
    fn an_ai_gets_the_names_and_never_the_values() {
        let v = v(r#"{"people":[{"email":"mara@example.com","joined":"2026-12-01","paid":12}],"open":true}"#);
        let b = brief("dashboard \"A\" { }", &[("crm".into(), v)]);
        assert!(b.contains("- crm: { people: [{ email: text, joined: date, paid: number }, \u{2026}], open: yes or no }"), "{b}");
        assert!(!b.contains("mara@"));
        assert!(b.contains("```dashboard\ndashboard \"A\" { }\n```"));
    }

    #[test]
    fn a_first_dashboard_fits_what_came() {
        for (j, want) in [
            (r#"{"sent":12,"replied":3}"#, vec!["number \"Sent\" { show x.sent }", "number \"Replied\""]),
            (r#"{"data":[{"day":"2026-12-02","sent":4,"id":9},{"day":"2026-12-01","sent":6,"id":8}]}"#, vec!["rows reverse(x.data)", "x day", "y sent", "show sum(x.data, sent)"]),
            (r#"[{"who":"A","state":"open"},{"who":"B","state":"open"},{"who":"C","state":"done"},{"who":"D","state":"done"}]"#, vec!["pie \"By state\" { rows group(x, state); by name; show count }", "column \"Who\" who"]),
            (r#"{"a b":{"open rate":0.4}}"#, vec![r#"show x["a b"]["open rate"]"#]),
            ("[1,2,3]", vec!["line \"X\" { rows x; y it }"]),
            (r#"{"text":"hello"}"#, vec!["It answered"]),
        ] {
            let v = v(j);
            let d = draft("Try", "  from x { json {} }", "x", &v);
            for w in want { assert!(d.contains(w), "{w} is not in\n{d}") }
            let p = board::plan(&d).unwrap_or_else(|e| panic!("{}\n{d}", e.why));
            let drawn = p.draw(700.0, &[v], false, 0);
            assert!(drawn.wrong.is_empty(), "{:?}\n{d}", drawn.wrong);
        }
    }

    #[test]
    fn a_place_is_called_after_its_address() {
        assert_eq!(["https://api.resend.com/emails", "https://mcp.instantly.ai/mcp", "https://table.com", "http://127.0.0.1:80/x"].map(name_of), ["resend", "instantly", "data", "data"]);
    }
}
