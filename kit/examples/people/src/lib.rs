//! People, the app in Sandstone: everybody by name, with how to reach them. The rows, finding somebody as you type, calling and
//! writing come from the kit. This says what is around them. Somebody's page is a note, and a note belongs to Sandstone.

use sandstone::*;

#[derive(Default)]
pub struct People {
    nobody: bool,
}

impl People {
    fn read(&mut self, app: &App) {
        self.nobody = app.first_person(app.folder(), "").is_ok_and(|p| p.is_none());
    }
}

impl Plugin for People {
    fn start(app: &mut App) -> People {
        let mut p = People::default();
        p.read(app);
        p
    }

    fn draw(&self, app: &App) -> Piece {
        let phone = app.phone();
        let new = |words: &str| button(words).strong().label("New person").key("new-person").on("add");
        let bring = button("From a contacts file").key("bring-people").on("bring");
        if self.nobody {
            let says = "Keep the phone numbers and emails of clients, friends or the plumber here. Type @ and a name in any note, and their page lists every note that mentions them.";
            let empty = column([
                text("Nobody here yet").size(17.0).weight(700).align("center").heading(),
                text(says).size(15.0).color("soft").wrap().align("center"),
                row([new("New person"), bring]).gap(8.0).align("center").wrap().above(14.0),
            ]);
            return column([empty.gap(8.0).width(app.width().min(420.0)).above(if phone { 58.0 } else { 84.0 })]).across("center");
        }
        let (find, words) = if phone { ("Name or work", "New") } else { ("Name, phone or what they do", "New person") };
        let top = row([field("find", find).icon("search").grow(1.0).on("first"), new(words).height(if phone { 44.0 } else { 38.0 })]).gap(8.0);
        let all = people_in(app.folder()).found_by("find").with(bring.plain());
        column([column([top, all]).gap(6.0).width(app.width().min(720.0)).above(if phone { 6.0 } else { 0.0 })]).across("center")
    }

    fn event(&mut self, e: Event, app: &mut App) {
        let done = match e {
            Event::Press("add") => app.new_person(app.folder().to_owned().as_str()),
            Event::Press("bring") => app.bring_people(),
            // Return in the field opens the first one there is.
            Event::Press("first") if !app.field("find").trim().is_empty() => match app.first_person(app.folder(), app.field("find")) {
                Ok(Some(p)) => app.open_note(&p.id),
                Ok(None) => Ok(()),
                Err(why) => Err(why),
            },
            Event::Open | Event::Changed => Ok(()),
            _ => return,
        };
        if let Err(why) = done { app.say(&why) }
        self.read(app);
    }
}

sandstone::plugin!(People, "../plugin.json");

#[cfg(test)]
mod tests {
    use super::*;
    use sandstone::testing::Test;

    fn some() -> Test<People> {
        let mut t = Test::<People>::new();
        for (id, name, does, folder) in [("a1", "Rosa Lind", "Florist", "2a"), ("b2", "Ben Achter", "Plumber", ""), ("c3", "Ana Bo", "Client", "")] {
            t.person(Contact { id: id.into(), name: name.into(), does: does.into(), folder: folder.into(), ..Contact::default() });
        }
        t.changed();
        t
    }

    fn found(d: &Json) -> Option<Json> {
        if d.get("is").str() == "people" { return Some(d.clone()) }
        d.get("in").list().iter().find_map(found)
    }

    #[test]
    fn everybody_is_there_and_the_field_finds_them() {
        let mut t = some();
        let p = found(&t.draw()).unwrap();
        assert_eq!((p.get("folder").str(), p.get("find").str()), ("", "find"));
        assert!(t.says("New person") && t.says("From a contacts file") && !t.says("Nobody here yet"));
        t.folder("2a");
        assert_eq!(found(&t.draw()).unwrap().get("folder").str(), "2a");
    }

    #[test]
    fn return_opens_the_first_one_that_is_found() {
        let mut t = some();
        t.press("first");
        assert!(t.did("open").is_empty());
        t.write("find", "plumb");
        t.press("first");
        assert_eq!(t.did("open")[0].get("note").str(), "b2");
        t.write("find", "astronaut");
        t.press("first");
        assert_eq!(t.did("open").len(), 1);
    }

    #[test]
    fn with_nobody_it_says_how_to_begin() {
        let mut t = Test::<People>::new();
        assert!(t.says("Nobody here yet") && t.says("New person") && found(&t.draw()).is_none());
        t.press("add");
        t.press("bring");
        assert_eq!((t.did("new_person").len(), t.did("bring_people").len()), (1, 1));
        t.person(Contact { id: "a1".into(), name: "Rosa Lind".into(), ..Contact::default() });
        t.changed();
        assert!(!t.says("Nobody here yet"));
        // Nobody in this folder.
        t.folder("2a");
        assert!(t.says("Nobody here yet"));
        t.press("add");
        assert_eq!(t.did("new_person")[1].get("folder").str(), "2a");
    }
}
