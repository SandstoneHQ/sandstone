//! Kanban, the app in Sandstone: the notes of a folder that have a status, in the columns of that folder. What a board is
//! and how it moves comes from the kit. This says what is on it, who it is for, and how columns are changed.

use sandstone::*;

#[derive(Default)]
pub struct Kanban {
    board: Board,
    /// Why there is none.
    no: String,
    /// Only the cards for this person are shown.
    only: String,
    /// Only the cards with this tag are shown.
    tag: String,
}

const STAGES: [(&str, &str); 4] = [("ideas", "Backlog"), ("doing", "In progress"), ("review", "Review"), ("done", "Done")];

impl Kanban {
    fn read(&mut self, app: &App) {
        match app.board(app.folder()) {
            Ok(b) => (self.board, self.no) = (b, String::new()),
            Err(why) => (self.board, self.no) = (Board::default(), why),
        }
    }

    /// The person whose cards are shown, as long as the board has any.
    fn only(&self) -> Option<&str> {
        Some(self.only.as_str()).filter(|w| self.board.people.iter().any(|p| p == w))
    }

    /// The tags on this board, the one that most cards have first.
    fn tags(&self) -> Vec<(String, usize)> {
        let mut all: Vec<(String, usize)> = Vec::new();
        for x in self.board.lanes.iter().flat_map(|l| &l.cards).flat_map(|c| &c.tags) {
            match all.iter_mut().find(|t| t.0 == *x) { Some(t) => t.1 += 1, None => all.push((x.clone(), 1)) }
        }
        all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        all
    }

    /// The tag whose cards are shown, as long as the board has any.
    fn tag(&self) -> Option<&str> {
        Some(self.tag.as_str()).filter(|w| self.board.lanes.iter().flat_map(|l| &l.cards).any(|c| c.tags.iter().any(|x| x == w)))
    }

    fn lane(&self, i: usize, l: &Lane) -> Piece {
        let c = &l.column;
        let cards = l.cards.iter().filter(|c| self.only().is_none_or(|w| c.people.iter().any(|p| p == w)) && self.tag().is_none_or(|w| c.tags.iter().any(|x| x == w))).map(|c| card(&c.note));
        let menu = self.board.may_change.then(|| self.menu(i, c));
        lane(&c.id, &c.name, cards.chain(menu)).stage(&c.stage).on(format!("add {}", c.id))
    }

    /// What can be done with a column.
    fn menu(&self, i: usize, c: &Column) -> Piece {
        let (id, n) = (&c.id, self.board.lanes.len());
        let name = row([field(&format!("name {id}"), "Status name").value(&c.name).focus().grow(1.0).on(format!("name {id}")), button("Save").strong().key("column-save").on(format!("name {id}"))]).gap(8.0).pad(5.0);
        let stages = STAGES.map(|(s, name)| tool(&format!("stage-{s}"), name).picked(c.stage == s).key(format!("stage-{s}")).on(format!("stage {id} {s}")));
        let stages = row([text("Progress").color("soft").grow(1.0)].into_iter().chain(stages)).pads(3.0, 9.0);
        let does = |icon, words, what: &str| tool(icon, words).key(what).on(format!("{what} {id}"));
        let moves = [(i > 0).then(|| does("left", "Move left", "left")), (i + 1 < n).then(|| does("right", "Move right", "right")), Some(does("plus", "Add a status after this", "after"))].into_iter().flatten();
        let last = if n > 1 { vec![rule(), does("trash", "Remove status", "remove")] } else { Vec::new() };
        menu(&format!("column {id}"), "Status", [name, stages, rule()].into_iter().chain(moves).chain(last)).label(format!("Change {}", c.name)).width(264.0)
    }

    /// Changes the columns with `f`, which gets the place of the one that was pressed.
    fn change(&mut self, id: &str, app: &mut App, f: impl FnOnce(&mut Vec<Column>, usize)) -> Answer<Vec<String>> {
        let mut all: Vec<Column> = self.board.lanes.iter().map(|l| l.column.clone()).collect();
        let Some(i) = all.iter().position(|c| c.id == id) else { return Ok(Vec::new()) };
        f(&mut all, i);
        app.set_columns(&self.board.folder, &all)
    }

    fn press(&mut self, what: &str, app: &mut App) -> Answer<()> {
        let (what, of) = what.split_once(' ').unwrap_or((what, ""));
        match what {
            "show" => app.show_folder(of),
            "only" => {
                self.only = if self.only == of { String::new() } else { of.into() };
                Ok(())
            }
            "tag" => {
                self.tag = of.into();
                Ok(())
            }
            "add" => {
                // The new card has no tag and is nobody's, so it would not be there.
                (self.only, self.tag) = Default::default();
                app.new_card(&self.board.folder, of)
            }
            "name" => {
                let name = app.field(&format!("name {of}")).trim().to_owned();
                if name.is_empty() { return Ok(()) }
                self.change(of, app, |all, i| all[i].name = name).map(drop)
            }
            "stage" => {
                let (id, stage) = of.rsplit_once(' ').unwrap_or_default();
                self.change(id, app, |all, i| all[i].stage = stage.into()).map(drop)
            }
            "left" => self.change(of, app, |all, i| if i > 0 { all.swap(i, i - 1) }).map(drop),
            "right" => self.change(of, app, |all, i| if i + 1 < all.len() { all.swap(i, i + 1) }).map(drop),
            "remove" => self.change(of, app, |all, i| if all.len() > 1 { all.remove(i); }).map(drop),
            "after" => {
                // It is there with its menu open, ready for its name.
                let at = self.board.lanes.iter().position(|l| l.column.id == of).map_or(0, |i| i + 1);
                let ids = self.change(of, app, |all, i| all.insert(i + 1, Column { id: String::new(), name: "New status".into(), stage: all[i].stage.clone() }))?;
                ids.get(at).map_or(Ok(()), |id| app.open_menu(&format!("column {id}")))
            }
            _ => Ok(()),
        }
    }
}

impl Plugin for Kanban {
    fn start(app: &mut App) -> Kanban {
        let mut k = Kanban::default();
        k.read(app);
        k
    }

    fn draw(&self, _: &App) -> Piece {
        if !self.no.is_empty() { return small(&self.no).wrap() }
        let b = &self.board;
        // More than one board, each with columns of its own, so here they are on the usual ones. Each is a press away.
        let boards = (!b.boards.is_empty()).then(|| small("Boards here").size(14.0)).into_iter()
            .chain(b.boards.iter().take(8).map(|(id, name)| row([text(name)]).pads(4.0, 10.0).radius(7.0).fill("wash").label(format!("Show {name}")).key(format!("board {id}")).on(format!("show {id}"))));
        let faces = b.people.iter().map(|p| {
            let on = self.only() == Some(p);
            person(p).key(format!("only {p}")).picked(on).label("Only {}").on(format!("only {p}")).tip(if on { "Show all cards" } else if *p == b.me { "Only your cards" } else { "Only {}" }).when(self.only().is_some() && !on, |f| f.faint(0.45))
        });
        let faces = (b.people.len() > 1).then(|| faces.take(24)).into_iter().flatten();
        let top: Vec<Piece> = tag_menu(&self.tags(), self.tag().unwrap_or("")).into_iter().chain(faces).collect();
        let faces = (!top.is_empty()).then(|| bar(top).align("end"));
        board(boards.chain(b.lanes.iter().enumerate().map(|(i, l)| self.lane(i, l))).chain(faces)).folder(&b.folder)
    }

    fn event(&mut self, e: Event, app: &mut App) {
        let done = match e {
            Event::Press(what) => self.press(what, app),
            Event::Command(what) => what.strip_prefix("change ").map_or(Ok(()), |id| app.open_menu(&format!("column {id}"))),
            Event::Drop { what, on, before } => app.put_card(&self.board.folder, what, on, before),
            Event::Open | Event::Changed => Ok(()),
            _ => return,
        };
        if let Err(why) = done { app.say(&why) }
        self.read(app);
    }
}

sandstone::plugin!(Kanban, "../plugin.json");

#[cfg(test)]
mod tests {
    use super::*;
    use sandstone::testing::Test;

    fn a_board() -> Board {
        let lane = |id: &str, name: &str, stage: &str, cards: &[(&str, &[&str])]| Lane {
            column: Column { id: id.into(), name: name.into(), stage: stage.into() },
            cards: cards.iter().map(|(n, who)| Card { note: (*n).into(), people: who.iter().map(|w| (*w).to_owned()).collect(), tags: Vec::new() }).collect(),
        };
        Board { folder: "f".into(), may_change: true, people: vec!["1".into(), "2".into()], me: "1".into(), lanes: vec![lane("a", "Later", "ideas", &[("n1", &["1"]), ("n2", &["2"])]), lane("b", "Now", "doing", &[("n3", &[])])], ..Board::default() }
    }

    fn open() -> Test<Kanban> {
        let mut t = Test::new();
        t.board("", a_board());
        t
    }

    fn notes(t: &Test<Kanban>) -> Vec<Vec<String>> {
        t.on_board("").lanes.iter().map(|l| l.cards.iter().map(|c| c.note.clone()).collect()).collect()
    }

    /// The cards that are drawn, column by column.
    fn drawn(t: &mut Test<Kanban>) -> Vec<usize> {
        t.draw().get("in").list().iter().filter(|l| l.get("is").str() == "lane").map(|l| l.get("in").list().iter().filter(|c| !c.str().is_empty()).count()).collect()
    }

    #[test]
    fn a_card_goes_where_it_is_dropped() {
        let mut t = open();
        t.drops("n1", "b", Some("n3"));
        assert_eq!(notes(&t), [vec!["n2"], vec!["n1", "n3"]]);
        t.drops("n1", "b", None);
        assert_eq!(notes(&t), [vec!["n2"], vec!["n3", "n1"]]);
        assert_eq!(drawn(&mut t), [1, 2]);
    }

    #[test]
    fn the_cards_of_one_person() {
        let mut t = open();
        t.press("only 2");
        assert_eq!(drawn(&mut t), [1, 0]);
        t.press("only 2");
        assert_eq!(drawn(&mut t), [2, 1]);
    }

    #[test]
    fn the_cards_with_a_tag() {
        let mut b = a_board();
        b.lanes[0].cards[0].tags = vec!["client".into(), "site visit".into()];
        b.lanes[1].cards[0].tags = vec!["client".into()];
        let mut t = Test::<Kanban>::new();
        t.board("", b);
        assert!(t.says("All tags"));
        t.press("tag client");
        assert_eq!(drawn(&mut t), [1, 1]);
        t.press("tag site visit");
        assert_eq!(drawn(&mut t), [1, 0]);
        t.press("only 2");
        assert_eq!(drawn(&mut t), [0, 0]);
        t.press("tag ");
        assert_eq!(drawn(&mut t), [1, 0]);
        // A new one is nobody's and has no tag, so all of them are there with it.
        t.press("add a");
        assert_eq!(drawn(&mut t).iter().sum::<usize>(), t.on_board("").lanes.iter().map(|l| l.cards.len()).sum::<usize>());
    }

    #[test]
    fn columns_change() {
        let names = |t: &Test<Kanban>| t.on_board("").lanes.iter().map(|l| format!("{} {}", l.column.name, l.column.stage)).collect::<Vec<_>>();
        let mut t = open();
        t.write("name a", "  Ideas ");
        t.press("name a");
        t.press("stage a review");
        t.press("right a");
        assert_eq!(names(&t), ["Now doing", "Ideas review"]);
        t.press("after b");
        assert_eq!(names(&t), ["Now doing", "New status doing", "Ideas review"]);
        assert_eq!(t.did("menu")[0].get("key").str(), "column c1");
        t.press("remove b");
        t.press("remove c1");
        assert_eq!(names(&t), ["Ideas review"]);
        assert!(!t.says("Remove status") && !t.draw().to_string().contains("remove a"), "the last one stays");
    }

    #[test]
    fn more_boards_are_a_press_away() {
        let mut t = Test::<Kanban>::new();
        t.board("", Board { mixed: true, may_change: false, folder: String::new(), boards: vec![("f".into(), "Tower".into())], ..a_board() });
        assert!(t.says("Boards here\nTower") && !t.draw().to_string().contains("column a"));
        t.board("f", Board { lanes: a_board().lanes[..1].to_vec(), ..a_board() });
        t.press("show f");
        t.changed();
        assert_eq!(drawn(&mut t), [2]);
    }

    #[test]
    fn it_says_why_there_is_none() {
        assert!(Test::<Kanban>::new().says("There is no such folder"));
    }
}
