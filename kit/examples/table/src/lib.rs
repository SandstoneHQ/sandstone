//! Table, the app in Sandstone: the notes of a folder as rows. How rows look, and opening a note and giving it another status or
//! day, comes from the kit, and so does keeping them in order. This says which notes and by which column.

use sandstone::*;

pub struct Table {
    by: String,
    /// The other way round.
    down: bool,
    /// Only the notes with this tag are shown.
    tag: String,
    /// Those there are to choose from.
    tags: Vec<(String, usize)>,
}

impl Table {
    fn look(&mut self, app: &App) {
        self.tags = app.tags(app.folder()).unwrap_or_default();
        // The last note with it is gone, or this is another folder.
        if !self.tags.iter().any(|t| t.0 == self.tag) { self.tag.clear() }
    }
}

impl Plugin for Table {
    fn start(app: &mut App) -> Table {
        let mut t = Table { by: "date".into(), down: false, tag: String::new(), tags: Vec::new() };
        t.look(app);
        t
    }

    fn draw(&self, app: &App) -> Piece {
        let rows = notes_in(app.folder()).sorted(&self.by, self.down).tagged(&self.tag).on("by");
        match tag_menu(&self.tags, &self.tag) { Some(m) => rows.with(bar([m]).align("end")), None => rows }
    }

    fn event(&mut self, e: Event, app: &mut App) {
        self.look(app);
        let (Event::Press(what) | Event::Command(what)) = e else { return };
        if let Some(tag) = what.strip_prefix("tag ") { return self.tag = tag.to_owned() }
        let Some(by) = what.strip_prefix("by ") else { return };
        // The same column again turns it around.
        self.down = self.by == by && !self.down;
        self.by = by.to_owned();
    }
}

sandstone::plugin!(Table, "../plugin.json");

#[cfg(test)]
mod tests {
    use super::*;
    use sandstone::testing::Test;

    fn order(t: &mut Test<Table>) -> (String, bool) {
        let p = t.draw();
        (p.get("by").str().to_owned(), p.get("down").is())
    }

    #[test]
    fn a_column_sorts_and_again_turns_it_around() {
        let mut t = Test::<Table>::new();
        assert_eq!(order(&mut t), ("date".into(), false));
        for (press, down) in [("by title", false), ("by title", true), ("by title", false), ("by edited", false), ("by date", false), ("by date", true)] {
            t.press(press);
            assert_eq!(order(&mut t), (press[3..].to_owned(), down));
        }
    }

    #[test]
    fn only_those_with_a_tag() {
        let mut t = Test::<Table>::new();
        assert!(!t.says("All tags"));
        let note = |id: &str, folder: &str, tags: &[&str]| Note { id: id.into(), folder: folder.into(), tags: tags.iter().map(|t| (*t).to_owned()).collect(), ..Note::default() };
        t.note(note("1", "a", &["client"]), "");
        t.note(note("2", "b", &["client", "trip"]), "");
        t.changed();
        assert!(t.says("All tags"));
        t.press("tag trip");
        assert_eq!(t.draw().get("tag").str(), "trip");
        // No note in this folder has it, so all of them are there.
        t.folder("a");
        t.changed();
        assert_eq!(t.draw().get("tag").str(), "");
    }

    #[test]
    fn it_is_of_the_folder_that_was_chosen() {
        let mut t = Test::<Table>::new();
        t.press("by status");
        assert_eq!(t.draw().get("folder").str(), "");
        t.folder("2a");
        assert_eq!(t.draw().get("folder").str(), "2a");
        assert_eq!(order(&mut t), ("status".into(), false));
    }
}
