//! Exchange rates: an amount in one currency and what it is in another, with how that went lately. The rates come from
//! frankfurter.dev, which gives those of the European Central Bank to anybody. Nothing about the person is sent.
//!
//! The rates are kept, so the page also works without a connection. A block in a note keeps which two it shows.

use sandstone::*;

const ALL: [&str; 12] = ["EUR", "USD", "GBP", "CHF", "JPY", "CAD", "AUD", "SEK", "NOK", "DKK", "PLN", "CZK"];
const DAYS: i32 = 90;

#[derive(Default)]
pub struct Rates {
    /// What a euro is in each, for each day.
    days: Vec<(Day, Vec<f64>)>,
    asked: Option<Day>,
    no: Option<String>,
    from: usize,
    to: usize,
}

fn which(s: &str) -> Option<usize> {
    ALL.iter().position(|c| *c == s)
}

fn write(n: f64) -> String {
    let s = if n.abs() >= 1000.0 { format!("{n:.0}") } else if n.abs() >= 1.0 { format!("{n:.2}") } else { format!("{n:.4}") };
    let (whole, rest) = s.split_once('.').map_or((s.as_str(), String::new()), |(a, b)| (a, format!(".{b}")));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 && !out.ends_with('-') { out.push(',') }
        out.push(c);
    }
    out + &rest
}

impl Rates {
    fn read(&mut self, app: &App) {
        let k = app.load("rates");
        self.days = k.get("days").list().iter().filter_map(|d| Some((Day::parse(d.at(0).str())?, d.at(1).list().iter().map(Json::num).collect::<Vec<f64>>()))).filter(|d| d.1.len() == ALL.len()).collect();
        self.asked = Day::parse(k.get("asked").str());
        self.from = which(app.load("from").str()).unwrap_or(0);
        self.to = which(app.load("to").str()).unwrap_or(1);
    }

    fn ask(&mut self, app: &mut App) {
        let today = app.today();
        if self.asked == Some(today) { return }
        let url = format!("https://api.frankfurter.dev/v1/{}..{today}?base=EUR&symbols={}", today - DAYS, ALL[1..].join(","));
        let got = app.web(&Web { url, ..Web::default() }).and_then(|t| Json::parse(&t).filter(|j| !j.get("rates").fields().is_empty()).ok_or_else(|| "The answer wasn\u{2019}t rates.".to_owned()));
        match got {
            Ok(j) => {
                self.days = j.get("rates").fields().iter().filter_map(|(d, r)| Some((Day::parse(d)?, ALL.iter().map(|c| if *c == "EUR" { 1.0 } else { r.get(c).num() }).collect::<Vec<f64>>()))).filter(|d| d.1.iter().all(|n| *n > 0.0)).collect();
                self.days.sort_by_key(|d| d.0);
                (self.asked, self.no) = (Some(today), None);
                let days = Json::List(self.days.iter().map(|(d, r)| Json::List(vec![Json::from(d.to_string()), Json::List(r.iter().map(|n| Json::Num(*n)).collect())])).collect());
                app.save("rates", Json::map().with("asked", today).with("days", days));
            }
            Err(why) => self.no = Some(why),
        }
    }

    /// The two that this place shows.
    fn pair(&self, app: &App) -> (usize, usize) {
        app.block().and_then(|_| { let (a, b) = app.block_text().split_once(' ')?; Some((which(a)?, which(b)?)) }).unwrap_or((self.from, self.to))
    }

    fn choose(&self, what: &str, on: usize) -> Piece {
        row(ALL.iter().enumerate().map(|(i, c)| row([text(*c).size(13.0).weight(if i == on { 650 } else { 450 })]).pads(7.0, 10.0).radius(8.0).fill(if i == on { "line" } else { "wash" })
            .label(format!("{what} {c}{}", if i == on { ", chosen" } else { "" })).key(format!("{what}-{c}")).on(format!("{what} {c}")))).gap(5.0).wrap()
    }
}

impl Plugin for Rates {
    fn start(app: &mut App) -> Rates {
        let mut r = Rates::default();
        r.read(app);
        r.ask(app);
        r
    }

    fn draw(&self, app: &App) -> Piece {
        let block = app.block().is_some();
        let Some((day, last)) = self.days.last() else {
            return column([text("No rates yet").size(16.0).weight(600), small(self.no.as_deref().unwrap_or("They come from the European Central Bank.")).wrap(), row([button("Try again").on("ask")]).pads(8.0, 0.0)]).gap(3.0).pad(if block { 14.0 } else { 0.0 });
        };
        let (a, b) = self.pair(app);
        let one = last[b] / last[a];
        let amount = if block { 1.0 } else { app.field("amount").replace([',', ' '], "").parse::<f64>().unwrap_or(1.0) };
        let result = text(format!("{} {}", write(amount * one), ALL[b])).size(if block { 26.0 } else { 34.0 }).weight(650).wrap();
        let first = self.days[0].1[b] / self.days[0].1[a];
        let change = (one / first - 1.0) * 100.0;
        let how = small(format!("1 {} is {} {} on {}. {} {:.1}% in three months.", ALL[a], write(one), ALL[b], day.short(), if change >= 0.0 { "Up" } else { "Down" }, change.abs())).wrap();
        let line = chart("line", self.days.iter().map(|d| d.0.short())).series(&format!("{} in {}", ALL[a], ALL[b]), self.days.iter().map(|d| d.1[b] / d.1[a])).set("high", if block { 110.0 } else { 220.0 });
        let old = (self.no.is_some()).then(|| row([small("These are the last ones we got.").grow(1.0), button("Try again").on("ask")]).gap(8.0));
        if block {
            let edit = (!app.block_reads_only()).then(|| row([button(format!("Swap {} and {}", ALL[a], ALL[b])).on("turn")]));
            return column([small(format!("1 {}", ALL[a])), result, how, line].into_iter().chain(edit)).gap(8.0).pad(14.0);
        }
        column([
            column([small("From"), self.choose("from", a)]).gap(6.0),
            column([small("To"), self.choose("to", b)]).gap(6.0),
            row([field("amount", "1").value("100").live().width(150.0), text(ALL[a]).color("soft"), button(format!("Swap {} and {}", ALL[a], ALL[b])).on("turn")]).gap(10.0).across("center").wrap(),
            column([result, how]).gap(4.0),
            line,
        ].into_iter().chain(old)).gap(20.0)
    }

    fn event(&mut self, e: Event, app: &mut App) {
        match e {
            Event::Press("ask") => {
                self.asked = None;
                self.ask(app);
            }
            Event::Press("turn") => {
                let (a, b) = self.pair(app);
                if app.block().is_some() { let _ = app.set_block_text(format!("{} {}", ALL[b], ALL[a])); } else {
                    (self.from, self.to) = (b, a);
                    app.save("from", ALL[b]);
                    app.save("to", ALL[a]);
                }
            }
            Event::Press(p) => if let Some((what, c)) = p.split_once(' ') && let Some(i) = which(c) {
                if what == "from" { self.from = i } else { self.to = i }
                app.save(what, c);
            },
            Event::Open | Event::Time => self.ask(app),
            Event::Changed => self.read(app),
            _ => {}
        }
    }
}

sandstone::plugin!(Rates, "../plugin.json");

#[cfg(test)]
mod tests {
    use super::*;
    use sandstone::testing::Test;

    fn answer() -> String {
        let one = |usd: f64| format!("{{{}}}", ALL[1..].iter().map(|c| format!("\"{c}\":{}", if *c == "USD" { usd } else { 2.0 })).collect::<Vec<_>>().join(","));
        format!(r#"{{"base":"EUR","rates":{{"2026-12-24":{},"2026-09-30":{}}}}}"#, one(1.25), one(1.0))
    }

    #[test]
    fn an_amount_is_changed() {
        let mut t = Test::<Rates>::new();
        t.web("https://api.frankfurter.dev/", Ok(&answer()));
        t.write("amount", "1,000");
        assert!(t.says("1,250 USD") && t.says("Up 25.0% in three months") && t.says("on 24 Dec"), "{}", t.words());
        t.press("turn");
        assert!(t.says("800.00 EUR"));
        t.press("to GBP");
        assert!(t.says("1,600 GBP"), "{}", t.words());
    }

    #[test]
    fn without_a_connection_the_last_ones_stay() {
        let mut t = Test::<Rates>::new();
        t.web("https://api.frankfurter.dev/", Err("There is no connection."));
        assert!(t.says("No rates yet") && t.says("There is no connection."));
        let mut t = Test::<Rates>::new();
        t.kept("rates", Json::parse(&format!(r#"{{"asked":"2026-12-20","days":[["2026-12-19",[1,1.5,{}]]]}}"#, vec!["2"; 10].join(","))).unwrap());
        t.web("https://api.frankfurter.dev/", Err("There is no connection."));
        assert!(t.says("1.50 USD") && t.says("These are the last ones"), "{}", t.words());
    }

    #[test]
    fn each_block_shows_its_own() {
        let mut t = Test::<Rates>::new();
        t.web("https://api.frankfurter.dev/", Ok(&answer()));
        t.block("USD EUR");
        assert!(t.says("0.8000 EUR"));
        t.press("turn");
        assert_eq!(t.block_text(), "EUR USD");
    }
}
