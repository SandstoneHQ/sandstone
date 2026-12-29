//! Writing: how many notes there are, when they were made, and in which folders and with which tags. It reads the notes
//! of the folders somebody chose, and keeps nothing.

use std::collections::BTreeMap;

use sandstone::*;

pub struct Writing {
    notes: Vec<Note>,
    /// Why there are none.
    no: Option<String>,
}

/// The day of a time in seconds. It is that day in Greenwich, which is near enough to count by.
fn day(seconds: i64) -> Day {
    Day(seconds.div_euclid(86_400) as i32)
}

impl Writing {
    fn read(&mut self, app: &App) {
        match app.notes(&Find::default()) {
            Ok(n) => (self.notes, self.no) = (n, None),
            Err(why) => (self.notes, self.no) = (Vec::new(), Some(why)),
        }
    }

    /// The most common ones first.
    fn most<'a>(&'a self, of: impl Fn(&'a Note) -> Vec<&'a str>) -> Vec<(&'a str, usize)> {
        let mut n: BTreeMap<&str, usize> = BTreeMap::new();
        for x in self.notes.iter().flat_map(of) { *n.entry(x).or_default() += 1 }
        let mut all: Vec<_> = n.into_iter().collect();
        all.sort_by_key(|x| std::cmp::Reverse(x.1));
        all
    }
}

fn number(n: usize, words: &str) -> Piece {
    column([small(words), text(n.to_string()).size(28.0).weight(650)]).gap(2.0).pads(14.0, 16.0).radius(10.0).border("line").grow(1.0)
}

fn part(words: &str, p: Piece) -> Piece {
    column([text(words).size(15.0).weight(600), p]).gap(10.0)
}

fn ranks(all: &[(&str, usize)]) -> Piece {
    let most = &all[..all.len().min(8)];
    chart("rank", most.iter().map(|x| x.0.to_owned())).series("Notes", most.iter().map(|x| x.1 as f64))
}

impl Plugin for Writing {
    fn start(app: &mut App) -> Writing {
        let mut w = Writing { notes: Vec::new(), no: None };
        w.read(app);
        w
    }

    fn draw(&self, app: &App) -> Piece {
        if self.notes.is_empty() {
            let why = if self.no.is_some() { "Choose the folders this may read in the menu at the top." } else { "There are no notes in the folders you chose." };
            return column([text("Nothing to count yet").size(16.0).weight(600), small(why).wrap()]).gap(3.0);
        }
        let today = app.today();
        let since = |n: i32| self.notes.iter().filter(|x| day(x.created) > today - n).count();
        let wide = app.width() >= 620.0;
        let numbers = row([number(self.notes.len(), "Notes"), number(since(7), if wide { "New in 7 days" } else { "7 days" }), number(since(30), if wide { "New in 30 days" } else { "30 days" })]).gap(if wide { 12.0 } else { 8.0 });

        // Twelve weeks, a square for each day.
        let from = today - (7 * 11 + today.weekday() as i32);
        let mut made: BTreeMap<Day, usize> = BTreeMap::new();
        for n in &self.notes {
            *made.entry(day(n.created)).or_default() += 1;
            if day(n.edited) != day(n.created) { *made.entry(day(n.edited)).or_default() += 1 }
        }
        let top = made.range(from..).map(|x| *x.1).max().unwrap_or(1).max(1);
        let squares = (0..84).filter(|i| from + *i <= today).map(|i| {
            let d = from + i;
            let n = made.get(&d).copied().unwrap_or(0);
            let color = if n == 0 { "wash".to_owned() } else { format!("ramp {:.2}", 0.25 + 0.75 * n as f32 / top as f32) };
            row([]).width(20.0).height(20.0).radius(5.0).fill(&color).at((i / 7) as f32 * 24.0, (i % 7) as f32 * 24.0)
                .tip(format!("{}: {}", d.short(), match n { 0 => "nothing".to_owned(), 1 => "1 note".into(), n => format!("{n} notes") }))
        });
        let days = part("Days you wrote", column([layer(284.0, 164.0, squares).width(app.width().min(284.0)), small("Each square is a day, and the last twelve weeks are here. The stronger its colour, the more notes.").wrap()]).gap(10.0));

        let folders = self.most(|n| vec![n.folder_name.as_str()]);
        let tags = self.most(|n| n.tags.iter().map(String::as_str).collect());
        let mut second = vec![part("Folders", ranks(&folders))];
        if !tags.is_empty() { second.push(part("Tags", ranks(&tags))) }
        let second = column(second).gap(26.0);
        let rest = if wide { row([days.width(300.0), second.grow(1.0)]).gap(40.0).across("start") } else { column([days, second]).gap(30.0) };
        column([numbers, rest]).gap(30.0)
    }

    fn event(&mut self, e: Event, app: &mut App) {
        if matches!(e, Event::Changed | Event::Open | Event::Time) { self.read(app) }
    }
}

sandstone::plugin!(Writing, "../plugin.json");

#[cfg(test)]
mod tests {
    use super::*;
    use sandstone::testing::Test;

    fn note(id: &str, folder: &str, days_ago: i64, tags: &[&str]) -> Note {
        let at = 20_815 * 86_400 - days_ago * 86_400 + 3600;
        Note { id: id.into(), title: id.into(), folder: folder.into(), folder_name: folder.into(), tags: tags.iter().map(|t| (*t).into()).collect(), created: at, edited: at, ..Note::default() }
    }

    #[test]
    fn notes_are_counted() {
        let mut t = Test::<Writing>::new();
        for (id, folder, ago, tags) in [("a", "Work", 0, &["idea"][..]), ("b", "Work", 5, &["idea", "tax"]), ("c", "Home", 20, &[]), ("d", "Home", 200, &[])] { t.note(note(id, folder, ago, tags), "") }
        let w = t.words();
        assert!(w.contains("Notes\n4") && w.contains("New in 7 days\n2") && w.contains("New in 30 days\n3"), "{w}");
        assert!(w.contains("Folders") && w.contains("Tags"));
        t.width(340.0);
        assert!(t.says("Days you wrote"));
    }

    #[test]
    fn without_a_folder_it_says_what_to_do() {
        let mut t = Test::<Writing>::new();
        t.not_allowed("notes");
        assert!(t.says("Choose the folders"));
    }
}
