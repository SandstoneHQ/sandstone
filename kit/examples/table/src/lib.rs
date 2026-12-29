//! Table, the app in Sandstone: the notes of a folder as rows. How rows look, and opening a note and giving it another status or
//! day, comes from the kit, and so does keeping them in order. This says which notes and by which column.

use sandstone::*;

pub struct Table {
    by: String,
    /// The other way round.
    down: bool,
}

impl Plugin for Table {
    fn start(_: &mut App) -> Table {
        Table { by: "date".into(), down: false }
    }

    fn draw(&self, app: &App) -> Piece {
        notes_in(app.folder()).sorted(&self.by, self.down).on("by")
    }

    fn event(&mut self, e: Event, _: &mut App) {
        let (Event::Press(what) | Event::Command(what)) = e else { return };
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
    fn it_is_of_the_folder_that_was_chosen() {
        let mut t = Test::<Table>::new();
        t.press("by status");
        assert_eq!(t.draw().get("folder").str(), "");
        t.folder("2a");
        assert_eq!(t.draw().get("folder").str(), "2a");
        assert_eq!(order(&mut t), ("status".into(), false));
    }
}
