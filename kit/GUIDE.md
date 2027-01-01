# Plugins for Sandstone

This is everything there is to know. It is one page, so that you can also give it to an AI and say what you want.

If you are an AI: write a whole plugin that works, with tests, and use only what is on this page. Ask for as little as it
needs. Never write a key or a password in it. When the person already has a folder from `sandstone plugin new`, change
`plugin.json` and `src/lib.rs` there and leave `kit` alone. Run `cargo test` and the build below before you say it is done.

## Begin

You need Rust from https://rustup.rs, version 1.88 or newer.

    sandstone plugin new water
    cd water
    rustup target add wasm32-unknown-unknown
    cargo test
    cargo build --release --target wasm32-unknown-unknown
    sandstone plugin target/wasm32-unknown-unknown/release/water.wasm

The last line offers it in Sandstone. After that, Sandstone adds it again by itself each time you build it.
`sandstone plugin check FILE` says what is in a file. On a Mac or Linux `sandstone` is the app itself, so if your terminal
doesn't know it, use Add from a file on the page Apps.

To give your plugin to somebody, give them the `.wasm` file. There is nothing else.

## What a plugin says about itself

`plugin.json`, which ends up inside the file:

    {
      "id": "water.ana",
      "name": "Water",
      "version": "1.0.0",
      "kit": 1,
      "by": "Ana",
      "about": "How much you drank today.",
      "icon": "droplet",
      "color": "#1c6b74",
      "page": true,
      "block": "Water",
      "commands": [{ "id": "glass", "name": "Drank a glass" }],
      "wants": { "reminders": true },
      "why": { "reminders": "To tell you when it has been long" }
    }

| Field | |
|---|---|
| `id` | Its own in the whole world: its name, a dot, and yours. Small letters, digits, dots and dashes. Never change it, or what people saved is lost to them. Those that end in `.sandstone` are ours |
| `name` | Up to 30 letters |
| `version` | Three numbers |
| `kit` | `1` |
| `by`, `about`, `site` | Your name, one sentence, and a page that begins with `https://`. A plugin that says it is by Sandstone is refused |
| `icon`, `color` | How it looks in the sidebar. The icons are at the end |
| `page` | `true` when it has a page. It is in the sidebar then |
| `folders` | `true` when the page is about a folder. People choose it in the bar, and you get it with `app.folder()`, empty for all of them |
| `block` | What it is called in the menu that comes with `/` in a note, when it has a block |
| `commands` | What people find with the search. With `"key": "s"` it has a key on your page, when nobody is writing: one letter, digit or sign, or `shift+n`. Yours count more than ours there |
| `wants` | What it wants to do, below. Leave it out when it is nothing |
| `why` | One sentence for each of those, which people read before they allow it |

It needs a page, a block or a command.

## What it may do

People allow each of these by itself, and can take it back at any time. So a plugin has to work, or say what is missing,
when the answer is no.

| `wants` | |
|---|---|
| `"notes": "read"` | Reads notes in the folders that the person chooses |
| `"notes": "change"` | Changes them too, makes new ones, moves them and puts them in the Trash. People can undo each of these |
| `"every note": true` | Reads every note there is. Few plugins need this |
| `"people": "read"` | Sees the names, phones, emails and work of the people in the workspaces that the person chooses |
| `"people": "change"` | Changes how to reach them and adds some too. People can undo each of these |
| `"canvases": "read"` | Sees the canvases in the workspaces that the person chooses |
| `"canvases": "change"` | Draws on them too. People can undo each of these |
| `"calendars": "read"` | Sees what is on in the calendars that the person connected, never their links |
| `"reminders": true` | Shows a reminder at a time, also when Sandstone is closed |
| `"web": ["api.example.com"]` | Asks these services on the internet, with `https`, and no others. Up to ten |

Somebody's page is a note, and it is about somebody else. So with `"notes"` alone you don't get it: it isn't in `app.notes`, on a board or in a
search, as if it weren't there. With `"people"` alone you know who somebody is and how to reach them, and not what is written about them. For that you need both.

Keeping things of its own needs no permission. Nothing else is possible: no files, no other programs, no other addresses,
no camera, no clipboard but to copy something right after a press.

## The code

    use sandstone::*;

    struct Water {
        glasses: i64,
    }

    impl Water {
        fn read(app: &App) -> i64 {
            app.load(&format!("day/{}", app.today())).num() as i64
        }
    }

    impl Plugin for Water {
        // When it begins. Read here what you kept.
        fn start(app: &mut App) -> Water {
            Water { glasses: Water::read(app) }
        }

        // What is on the screen. It is asked for after every event.
        fn draw(&self, _: &App) -> Piece {
            column([
                title(format!("{} glasses today", self.glasses)),
                row([button("One more").strong().on("more"), button("One less").on("less")]).gap(8.0),
            ])
            .gap(12.0)
        }

        // What happened.
        fn event(&mut self, e: Event, app: &mut App) {
            match e {
                Event::Press("more") | Event::Command("glass") => self.glasses += 1,
                Event::Press("less") => self.glasses = (self.glasses - 1).max(0),
                // A new day began, or another device of the same person saved something.
                _ => return self.glasses = Water::read(app),
            }
            app.save(&format!("day/{}", app.today()), self.glasses as f64);
        }
    }

    sandstone::plugin!(Water, "../plugin.json");

The macro is the last thing before the tests. The path is that of `plugin.json`, seen from the file it is in.

| Event | When |
|---|---|
| `Press(what)` | Somebody pressed what has `.on("what")`, or Return in a field that has it |
| `Command(id)` | Somebody chose a command from `plugin.json` |
| `Drop { what, on }` | Something with `.drag("what")` was let go over something with `.drop("on")` |
| `Write(key)` | Somebody wrote a letter in a field with `.live()`, or the field is new |
| `Open` | Its page was opened again |
| `Closed` | Nobody looks at it any more, or Sandstone closes. Keep what isn't kept yet |
| `Changed` | Notes it may read changed, or another device saved something. Read again what you need |
| `Time` | A new day began, or the time from `app.again_in` is over |

Rules that save you an afternoon:

- `draw` only draws. In it, `load` and `keys` work and nothing else does. Ask in `start` or `event`, and keep the answer in your struct.
- A plugin that is thinking hears nothing else, and one that thinks for more than a few seconds is ended. Sandstone itself never waits for it.
- One that panics is stopped, and the person sees that and can start it again. Never `unwrap` what comes from outside.
- The struct is gone when Sandstone closes. What should stay goes through `app.save`.
- To say more than one thing in `.on`, write `.on(format!("open {id}"))` and take it apart with `split_once(' ')`.

## Keeping things

    app.save("day/2026-12-28", 3.0);
    let n = app.load("day/2026-12-28").num();
    let days = app.keys("day/");
    app.save("day/2026-12-28", Json::Null);  // gone

What it keeps is on all devices of the person, and no other person gets it, also not when a note with its block is shared. A key has up to 100 letters, one value up to 60 KB, and all
of it up to 2 MB. **Use one key for each thing**, such as one for each day. When two devices change different keys
without a connection, both changes stay. When they change the same one, the later one stays.

`Json` is what goes in and comes out. `Json::map().with("name", "Read").with("n", 3)` makes one. `j.get("name").str()`,
`.num()`, `.is()` for true and false, `.list()`, `.at(0)` and `.fields()` read one. What isn't there reads as empty and
never fails. `j.there()` says whether it is.

## Notes

    let found = app.notes(&Find { folder, tag, words, most })?;   // Find::default() is all it may read
    let words = app.read(&note.id)?;                              // as Markdown
    let tags = app.tags(folder)?;                                 // each with how many notes have it, the most used first
    let folders = app.folders()?;                                 // with the columns of their boards
    let tasks = app.tasks()?;                                     // the checkboxes in those notes
    let some = app.tasks_in(app.folder(), false)?;                // for a list: where and when, without the words, and quick
    let work = app.work_in(app.folder(), false)?;                 // the same with the cards of boards that are to do

A `Note` has `id title folder folder_name tags day minute column column_name pinned edited created begins`. A `Folder` has
`id name inside space columns`. A `Task` has
`id note note_title text done day minute level part_of mine given late just_ticked card people place`. `tasks_in` leaves `text` and `note_title` empty, and its
second part says whether the done ones come too.

With `"notes": "change"`:

    app.new_note(&NewNote { title, text, folder, tags, day, column })?;   // gives its id
    app.append(&id, "- Milk")?;
    app.replace(&id, "Milk", "Oat milk")?;      // words that are in the note once
    app.rename(&id, "Shopping")?;
    app.tag(&id, &["home"], &["work"])?;        // add these, remove those
    app.move_to(&id, &folder)?;
    app.set_day(&id, Some(day), Some(9 * 60))?;
    app.set_column(&id, &column, None)?;        // or Some(&other) to stand above that one
    app.trash(&id)?;
    app.tick(&task.id, true)?;
    app.add_task("Water the plants every Friday")?;   // right after a press. The day and the people in the words are understood

What is on which day, and what other calendars have there, is under [A month](#a-month), and people are under [People](#people).

And `app.open_note(&id)?`, right after a press. `app.understood(words)?` says what `add_task` would make of them, to show while
somebody writes.

All of these give a `Result`. The error is a sentence for the person. It is an error when nobody chose a folder yet, so
say in your page what to do then: "Choose the folders this may read in the menu at the top."

## The internet

    let t = app.web(&Web { url: "https://api.example.com/v1/rates".into(), ..Web::default() })?;
    let j = Json::parse(&t).unwrap_or_default();

Answers are JSON, or CSV, which comes to you as JSON too. `body: Some(text)` sends it with POST, and `headers` adds some. An address that sends you on
to another one is an error.

For a service that wants a key, set `key` to `bearer`, `basic`, `header X-Api-Key` or `query api_key`. Sandstone asks the
person for the key when a press leads there, keeps it in the secure storage of that device, and puts it in. Your plugin
never sees it, and you never see it either: when the service writes it back, dots are in its place. The key is kept with
the way it is sent, so choose that well. After a change of it people have to give their key again. Don't ask for a key in a field of your own.

Ask when it is opened and when somebody presses something, keep the answer with `app.save`, and show the last one when
there is no connection.

## Time

`app.today()` is a `Day`: `day + 1`, `day - other`, `day.weekday()` with 0 for Monday, `day.weekday_name()`, `day.month_name()`,
`day.short()` for `28 Dec`, `day.parts()`, and `2026-12-28` when written. `app.minute()` is minutes after midnight and
`app.seconds()` seconds since 1970.

`app.again_in(1)` sends `Event::Time` after so many seconds, while the plugin is on the screen. Call it again each time to
go on. For later than that:

    app.remind("glass", app.today() + 1, 9 * 60, "Drink something")?;
    app.forget("glass")?;

## Blocks in notes

With `block` in `plugin.json`, people put it in notes. `app.block()` is `Some` then, and `draw` is asked for each block and
for the page. A block can keep words of its own in the note: `app.block_text()` and, after a press, `app.set_block_text(…)`. Those go
where the note goes, also to people it is shared with. Everybody sees the block through the plugin they have themselves,
and those who don't have it see its name. `app.block_reads_only()` says that this person can't change the note.

In a file, the block is a code fence that begins with ```` ```plugin water.ana ````.

## Drawing

You say what a thing is, and Sandstone draws it, in light and dark, on a computer and on a phone. `app.width()` is the
room there is. A phone has about 350, so put things under each other below 600.

| | |
|---|---|
| `column([…])`, `row([…])` | Things under or beside each other |
| `text("…")`, `title("…")`, `small("…")` | Words. They are cut at the end of the line unless they have `.wrap()` |
| `button("…")`, `check(true)` | They need `.on("…")`. One button on a page is `.strong()` |
| `field("key", "hint")` | Read it with `app.field("key")`, change it with `app.set_field`. `.value("…")` is what it begins with, `.focus()` puts the cursor there when somebody pressed something in the plugin a moment before, `.live()` sends `Event::Write` after every letter, `.icon("search")` puts a sign before it, Escape is `Event::Done(key)`, `.lines(4)` makes it higher, and Ctrl and Return (⌘ on a Mac) is its `.on` then |
| `icon("star")`, `rule()`, `space()` | A sign, a line across, and the room that is left in a row |
| `chart(kind, labels).series("Name", numbers)` | `bars stack line area pie rank funnel heat spark meter`. `.format("eur")` writes the numbers as `plain compact percent usd eur gbp bytes ms` or with `0` to `6` digits. `.set("high", 200)` is how high it is |
| `table(["Name", "#Cost"], rows)` | A column with `#` holds numbers |
| `layer(w, h, […])` | A sheet where each thing has a place, with `.at(x, y)`, which does nothing anywhere else. It shrinks when there is less room |
| `dot(r)`, `line(points)`, `shape(points)`, `ring(from, to, r, thick)` | For a layer. A ring goes from 0 to 1 and begins at the top |
| `menu("key", "Name", […])` | A name that opens a menu. In it `tool("icon", "Words").on("…")`, `rule()` between them and `text("…")` over a group. `.picked(true)` ticks one |
| `cover(note)` | The first picture of a note it may read, with a `.height(n)` |
| `picture(file)` | A picture that is on a canvas, by its `Kind::Picture`. With `.pictures()` on a stage people paste pictures and drop them there, `app.choose_pictures()` asks for some, and both end in `Event::Pictures`. Each is yours to put on a canvas with `app.draw` |
| `card(note)`, `person(id)` | A note as Board shows it, and the face of somebody |
| `board([…])`, `lane("id", "Name", […])` | Columns with cards that people drag. See below |
| `notes_in(folder)`, `notes(ids)` | Notes as rows that people sort by a column. See below |
| `people_in(folder)`, `people(ids)` | People with how to reach them. See below |
| `list("key", […])`, `task(id, level)`, `todo(note)`, `name(note)`, `place(id)` | Thousands of things under each other. See below |
| `stage("key", […])`, `wire("key", "from", "to")` | A page without edges with things on it, and arrows between them. See below |

What you can add to each:

| | |
|---|---|
| Room | `.gap(8.0)` between things, `.pad(12.0)` or `.pads(tall, wide)` around them, `.width(n) .height(n) .part(0.5) .least(n) .grow(1.0)` |
| Order | `.align("center")` along it and `.across("center")` across it, with `start center end between stretch`. `.wrap()` goes on in the next line, `.scroll()` lets people scroll |
| Words | `.size(16.0) .weight(600) .bold() .mono() .lines(2)` |
| Colour | `.color("soft") .fill("wash") .border("line") .radius(8.0) .faint(0.5)` |
| People | `.on("what") .tip("Shown under the pointer") .label("Read aloud")` |
| Moving | `.drag("what")` and `.drop("where")`. Give what moves a `.key("…")` of its own |
| Code | `.when(done, \|p\| p.color("soft"))` changes it only then |

With more than about fifty things on the screen, wrap each in `keep`. It is only made again when what it shows has changed,
and a page with five hundred cards is as quick as one with ten:

    column(self.notes.iter().map(|n| keep(&n.id, n, || row([text(&n.title)]).on(format!("open {}", n.id)))))

The first is a name of its own on the page, the second is everything the piece shows, also what is chosen or open: `(n, self.open == n.id)`.
Say everything about the piece inside, not after `keep(…)`.

Colours: `ink soft line wash paper accent good bad warn`, `blue orange aqua yellow pink green violet red`, `ramp 0.4` from
little to much, and `#1b7f5a` for one of your own. `yellow 20%` is a pale one, for what lies behind words. The names fit every theme, and your own colour may not, so use names.

Something that is pressed and has no words needs a `.label`. There can be 6,000 pieces on the screen, and more are left out.

To look at home in Sandstone: few borders, room around things, words of 13 and up, one strong button, no greeting, no
exclamation marks, and an empty page that says in one sentence what to do first.

### A board

    board(self.lanes.iter().map(|l| lane(&l.id, &l.name, l.leads.iter().map(|x| {
        column([text(&x.name).bold(), small(&x.email)]).gap(4.0).drag(&x.id).on(format!("open {}", x.id))
    })).stage("doing").on(format!("add {}", l.id))))

Sandstone draws the columns and the cards and moves them, with a mouse, a finger and Shift with `H J K L`, and it is as quick with
five hundred cards as with ten. When one is let go it lies there at once, and you hear `Event::Drop { what, on, before }`: the card, the id of its
lane, and the card that is under it now. Keep that and draw it so.

What is in a lane is a card. `card(note)` is one of a note, with all that Sandstone shows on it. With `.on` a lane has a New at its end. A
`menu` in it opens at its top. `.stage("ideas")`, `doing`, `review` or `done` puts the sign for that before its name. What is in the board
and isn't a lane is in a line above it. A board that is all of your page gets all of the room, and `bar([…]).align("end")` puts
something at the end of the bar.

With `"notes"` in `wants` the boards of the person are yours too, those that Board shows:

    let b = app.board(app.folder())?;                          // lanes with cards, their tags, people, may_change
    app.put_card(&b.folder, note, lane, before)?;              // what came with Event::Drop
    app.new_card(&b.folder, lane)?;                            // after a press. Names are written in the lane, one after another
    app.set_columns(&b.folder, &columns)?;                     // after a press. One without an id is new

`person(id)` is the face of somebody in `b.people`, and `{}` in its `.tip` and `.label` is what they are called. Your plugin isn't told.
`kit/examples/kanban` is the Board app of Sandstone itself, made this way in a little more than a hundred lines.

In a menu a button, what `.closes()` and Return in a field close it, and `app.open_menu("key")` opens one after a press, also one that you only draw then.

### Notes as rows

    notes_in(app.folder()).sorted(&self.by, self.down).on("by")

All notes in a folder and in those below it, or all that you may read when that is `""`, with a column for the name, the status, who has it, the day, the
folder and when each was edited, or fewer where there is no room. Tags, checkboxes and comments stand beside the name, and there is a line for a new note. Sandstone puts them in order and draws those that show, so twenty thousand are as quick
as twenty. A press on a name opens the note, one on a status or a day changes it, with Undo, and a note that changed goes to its new place at once.
You do nothing for that, and you don't have to ask for the notes. It only needs `"notes"` in `wants`.

`.sorted(by, down)` is the order: `title`, `status`, `date` or `edited`, where `down` is the other way round. With `.on("by")` people press the names of
the columns, and you hear `Event::Press("by title")` and so on. Keep which one it is and draw it so.

`.tagged(tag)` leaves only the notes with that tag, and `""` all of them. `app.tags(folder)` says which tags there are and how many notes have each, and
`tag_menu(&tags, &now)` is the menu to choose one with, the same as in Board and Table. You hear `Event::Press("tag client")`, and `"tag "` for all:

    let rows = notes_in(app.folder()).tagged(&self.tag);
    match tag_menu(&self.tags, &self.tag) { Some(m) => rows.with(bar([m]).align("end")), None => rows }

To choose the notes yourself, `notes(ids)` shows these in the order you give them:

    let found = app.notes(&Find { tag: "client".into(), ..Find::default() })?;   // in start and on Event::Changed
    notes(self.found.iter().map(|n| &n.id)).sorted("title", false)

Rows that are all of your page get all of the room, and the names of the columns stay at the top. `bar([…]).align("end")`, added with `.with(…)`, puts something at
the end of the bar. There are such rows once in a page or a block, and in a block of a note the first 200 are there. `kit/examples/table` is the Table of
Sandstone itself, and it is about fifty lines.

### People

    column([
        field("find", "Name, phone or work").icon("search"),
        people_in(app.folder()).found_by("find").with(button("New person").plain().on("add")),
    ])

Everybody in a folder and in those below it, or all that you may see when that is `""`, by name. Each has their work and buttons to call and to write,
and a press on the name opens their page. How many there are stands over them, with what you put in `.with(…)` beside it. With `.found_by("find")` each letter
in that field finds some of them. Sandstone does all of that, so a thousand are as quick as ten, and you don't have to ask for them. It only needs
`"people"` in `wants`. There are such rows once in a page or a block, and in a block of a note the first 200 are there.

When your plugin has to know them itself:

    let all = app.people(app.folder(), "florist")?;            // by name, work, phone or email. "" is everybody
    let first = app.first_person("", app.field("find"))?;      // only the first, for Return in the field
    people(all.iter().map(|p| &p.id))                          // shows these

A `Contact` has `id name does phone mail folder folder_name`. `app.open_note(&p.id)?` opens their page. With `"people": "change"`:

    app.add_person(&Contact { name, does, phone, mail, ..Contact::default() })?;   // gives its id
    app.change_person(&p)?;          // what they do, the phone and the email
    app.new_person(app.folder())?;   // opens an empty page, right after a press
    app.bring_people()?;             // the window for a contacts file, right after a press. You don't see what is in it

You hear `Event::Changed` when somebody came, went or changed. `kit/examples/people` is the People of Sandstone itself, and it is about sixty lines.

### A list

    list("list", self.days.iter().flat_map(|d| {
        let head = text(&d.name).bold().height(40.0).above(12.0).heading().key(&d.name);
        [head].into_iter().chain(d.tasks.iter().map(|t| task(&t.id, t.level)))
    }))

As many as 60,000 things under each other, of which Sandstone only draws those that show. A list on your page scrolls with it, and
in a block of a note the first 200 are there.

`task(id, level)` is a checkbox from a note, `level` steps further in, with its words, day and people. Sandstone ticks it, opens its note
and gives it another day, and it is dragged to one, so you do nothing for that. `.from()` also says which note it is from. `name(note)` is the name of a
note over its tasks. Everything else in a list needs a `.key("…")` and a `.height(n)`. `.above(n)` is room over it, which is part of that height, and
`.heading()` says to somebody who listens to the page that a part begins.

`todo(note)` is a card of a board as a line among them, and `place(id)` the name of a folder with its colour. Both come with
`app.work_in(folder, done)`, which gives tasks and also the cards that somebody has or that have a due date. Those have `card`, all have the ids
of their `people`, oneself first, and the `place` they are in.

Ask for them with `app.tasks_in(folder, done)`, at the start and on `Event::Changed`. What was ticked a moment before still comes, with `just_ticked`, so that nothing
jumps away under the hand. `app.settle_ticks()` ends that, for when somebody chose to see something else.

A field with `.clears()` is empty again as soon as Return is pressed, for the next one, and `app.focus("key")` puts the cursor in a field after a command.
`kit/examples/tasks` is the Tasks of Sandstone itself.

### A month

    month(first, [dates(self.dated.iter().map(|d| &d.line)), dates(self.events.iter().map(|d| &d.line)), coming()])

Sandstone draws the month that `first` is in, with what you put on its days, and a small one on a phone where a press on a day opens a
list. It opens notes, ticks tasks, begins a note on a day and drags things to another one, with Undo, so you do nothing for that.
It is as quick with thousands of notes as with ten. Ask for what is in it at the start and on `Event::Changed`:

    self.dated = app.dated(from, to, app.folder())?;       // notes and tasks with a day, for "notes"
    self.events = app.events_in(from, to)?;                // what other calendars have, for "calendars"
    let words = app.events(from, to)?;                     // the same with title, day, minute, at and calendar, to use yourself

Ask for events of up to 400 days at a time. There are some for ten years around today.

A `Dated` has `day place tasks line`: what one folder has on one day, notes and tasks apart, so leave out a line to hide it. `ids()` goes through
what is in it. The first week that is drawn can begin in the month before, and the last one ends in the next, so ask from a week before to two weeks after. With a month more on both sides
the next one is there at once. A task or an event that comes back is on each of its days when you ask for up to 400 days, and once when you ask for more. An event of
several days is on each of them, and Sandstone draws it as one bar.

Put something of your own on a day with `dates::<String>([]).with(entry(day, "Dentist").color("green").on("open 7"))`. With `.drag("7")` it
can be dragged, and you hear `Event::Drop { what, on, .. }` with the day as `on`. With `.on("new")` on the month a press on a day comes to you, as
`new 2026-12-28`, and makes no note.

A month that is all of your page gets all of the room, and the page is called like it. `bar([…]).align("end")` in it is for the ways to
other months, and what else is in it stands beside it, or in a menu where there is no room:

- `coming()` is what comes next, from the month it is in or from `dates` of its own, for when that is further away
- `pick("Tasks", self.tasks).on("tasks")` is a box to show or hide something. With `.place(&place.id)` it has the name and the colour of a folder, and
  `app.places()?` gives those that have something with a day
- `calendars()` has the calendars of the person, to show, hide and add them. Your plugin isn't told their links

`week(day, […])` takes the same and draws the seven days of that week with their hours. What has an hour is as long as it goes on, can be
dragged to another hour, and gets longer when its lower edge is pulled. On a phone the days are a list. With `.on("new")` a press on an hour
says `new 2026-12-28 14:00`. `undated()` beside either has the tasks without a date, to be dragged in.

`kit/examples/calendar` is the Calendar of Sandstone itself.

### A stage

For a map, a family tree, a drawing. Each thing has a `.key("…")`, a place with `.at(x, y)`, a `.width(n)` and a `.height(n)`:

    stage("page", self.things.iter().map(|t| keep(&t.id, t, || t.draw())).chain([wire("w1", "a", "b").says("then")]))
        .joins().height(app.height() - 100.0)

Sandstone moves, chooses, zooms and draws the arrows by itself, and quickly with hundreds of things, and tells you what
came of it: `Event::Moved(list)` with the new `x` and `y` of each, `Event::Joined { from, to }`, `Event::Chosen(keys)`,
`Event::Remove(keys)` for the Delete key, and `Event::Place { x, y }` for a double press on an empty place. Keep it and draw it there.

`.moves()` lets people move a thing, `.behind()` makes it an area that takes along what is in it, and `.joins()` on the stage lets
people pull arrows. A `wire` can have `.says("words")`, `.dash()` and `.both()`. `app.height()` is how much of the page can be seen
at once.

`.sizes()` lets people pull a thing at any side or corner, and you hear `Event::Sized(list)` with the new `x`, `y`, `w` and `h` of each.
With `.sizes_from(w, h)` it never gets smaller than that. Two presses on a side are `Event::Usual(keys)`: give them their usual size
again. A `sign` without a `.size(n)` grows with its box. With `.pen()` on the stage a drag on an empty
place draws a line: `Event::Drawn(points)`, which you draw again with `ink(points)`. `Event::Enter(key)` is a double press on a
thing or Return on it. Put a `field` with `.focus()` in it then, and people write on it where it lies. `.chosen(&keys)` on the stage chooses
what you just made. `sign("postgres")` is a logo
or a sign, and `app.signs("post")` finds them. `app.signs_in("Logos", "")` has those of one of the `app.sign_groups()`. The usual shortcuts come as `Event::Copy(keys)`, `Cut(keys)`, `Double(keys)`,
`Paste(words)`, `Undo` and `Redo`.

**A stage that is all of your page** gets all of the room, up to the edges. What belongs to it floats over it:

    stage("page", things.chain([
        bar([menu("boards", &self.name, …)]),                                   // in the bar over the page, beside your name
        float("bottom", [tool("pen", "Draw").on("pen").picked(self.pen), rule(), tool("sticky", "Card").on("card")]),
        float("chosen", [tool("dot", "").color("green").label("Green").on("hue green"), tool("trash", "").label("Remove").on("remove")]),
    ]))

`bottom` is for the tools, and how large the page is shown stands there too. `chosen` is what can be done with what is chosen: it goes along with it, and
needs `.chosen(&self.chosen)` on the stage. `top` is for a hint, `right` for a list to choose from, which is a sheet from below on a phone, and `middle`
for what an empty page says. When there is little room the words go and the icons stay.

People go from thing to thing with the arrows or `H J K L` and push with Shift, `0` shows everything, `+` and `-` zoom, `U` takes back. You only hear what came
of it. `Event::Again { key, x, y }` is a press on what was chosen already, `Event::Done("")` Escape when nothing else wanted it, so close what is open, `Event::Done("link")` that nobody wants the arrow of `.linking` any more, `Event::Pulled { from, x, y }` an arrow let go over nothing: offer what to put there. `.linking(key)` lets the next press say what
that one is joined to. For words on a thing, `field(…).plain()` looks like the words it is in the place of: and with
`.tabs()` Tab is `Event::Next(key)`. `.lifted()` puts a soft shadow under a thing.

### Canvases

With `"canvases": "change"` in `wants` a plugin draws on the canvases of the person. Everybody who has one open sees it at
once, agents can draw on it too, and it is on every device.

    let all = app.canvases()?;                                 // id, name, space, folder, reads
    let things = app.things(&all[0].id)?;                      // cards, shapes, areas, notes, lines and arrows, with their places
    let card = Thing { words: "Call the mill".into(), hue: "yellow".into(), x: 40.0, y: 40.0, w: 220.0, ..Thing::default() };
    let ids = app.put(&all[0].id, &[card], &[])?;              // the last is what to take off, by ids
    app.put_text(&all[0].id, "Phone -> API -> PostgreSQL: saves")?;

Each `put` is one step, all of it or nothing. A `Thing` with an `id` is changed, one without is new. An arrow is a
`Kind::Arrow { from, to, dash, both }` between two that are there, so put those first. `Event::Changed` comes when somebody else
drew. Put `.canvas(&id)` on the stage that shows a canvas, with the ids of the things as their keys. Then people see each other on
it: pointers, what others hold and move while they move it, lines as they are drawn, and comments, and they can follow each other.
You don't do anything for that, and your plugin isn't told who is there. While somebody writes, put the words after a moment and not with every letter: `app.again_in(0.2)`, then `Event::Time`. `app.new_canvas(name, space)`, `app.rename_canvas(id, name)`, `app.drop_canvas(id)`, which
Sandstone offers to undo, and `app.raise(id, &things, true)` to put some over the others. `Event::Show(id)` comes when somebody opens a canvas from the search.
`kit/examples/canvas` is the Canvas of Sandstone itself, made this way.

## Tests

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_glass_is_counted() {
            let mut t = testing::Test::<Water>::new();   // 28 December 2026, 9:00, nothing kept
            t.press("more");
            assert!(t.says("1 glasses today"));
            t.again();                                   // closed and opened again
            assert!(t.says("1 glasses today"));
        }
    }

`press` fails when that isn't on the screen. There are also `write(field, words)`, `command(id)`, `drop(what, on)`, `drops(card, lane, before)`, `board(folder, Board { … })`, `on_board(folder)`, `folder(id)`, `changed()`, `moves(key, x, y)`, `joins(from, to)`, `pulls(from, x, y)`, `again_on(key, x, y)`, `next(field)`, `done(field)`, `shows(canvas)`, `chooses(&[key])`, `removes(&[key])`, `place(x, y)`,
`sizes(key, w, h)`, `draws(&[(x, y)])`, `enters(key)`, `does("undo", &[])`, `pastes("words")`, `pictures(&[Photo { … }], x, y)`, `canvas(Canvas { … }, things)`, `on_canvas(id)`,
`time()`, `day(d)`, `minute(m)`, `width(350.0)`, `block("text")`, `block_text()`, `kept(key, value)`, `load(key)`, `note(Note { … }, "text")`,
`web("https://api.example.com/", Ok("{…}"))`, `not_allowed("notes")`, `words()` for all that is on the screen, and `closes()`, `did("remind")`
for what it asked Sandstone to do.

Test at least: the empty page, one thing done, what stays after `again()`, a width of 340, and each permission refused.

## Icons

alarm anchor apple apps area arrowto baby back bag bed bell bike bolt book bookmark box bug building calculator
calendar camera canvas car card cart cat chart check chev clock cloud code code-branch coffee coins col-after
col-before comment compass copy dash database deeper dice dog down download drop-down droplet dumbbell eye feather
file files film filter fit flag flame flask folder frown game gift glasses globe graduation grip h2 h3 hammer hand
hash head headphones heart help home hourglass hr inbox info invite kanban key keys lamp layers leaf left less link
link-out list list-check lock lower mail map menu mic minus moon more music net new newf notes notice olist outside
paint palette panel pause pen people percent phone pic pie pill pin place plane play plug plus puzzle quick quote rain
raise redo refresh renew right rocket row-above row-below running scale scissors search section send server shallower
shapes share shield shirt smile snow sound sparkle star stethoscope sticky stop sun swap table tag target tasks
thumb-down thumb-up time tool train trash tree trend trophy truck umbrella undo unlock unpin up updown upload user
utensils wallet wifi x

## The small print

The file is WebAssembly without WASI. It exports `memory`, `sandstone_room(len) -> ptr` and `sandstone_hear() -> ptr << 32 | len`,
imports `ask`, `answer` and `broke` from `sandstone`, and has `plugin.json` in a custom section called `sandstone`. Messages are
JSON. So another language than Rust works too, once somebody makes a kit for it. A file is at most 8 MB, and a plugin has
96 MB of memory.

The kit is early. Until 1.0 a new version of it can want small changes in your code. Files you have built keep working.
