# Plugins, from the inside

`kit/GUIDE.md` is for people who make plugins. This page is for people who work on Sandstone.

A plugin is one WebAssembly file. In it is a section called `sandstone` with JSON that says what it is and what it
wants, so both are known before any of it runs. Sandstone runs it with wasmi, which works on every system Sandstone is
on and never makes machine code out of what somebody else wrote.

| File in `src/plug` | What it does |
|---|---|
| `about.rs` | what a plugin says about itself, and every permission there is |
| `cell.rs` | the box: 8 MB of file, 96 MB of memory, a limit on work and on questions for each time it is told something |
| `asks.rs` | every question a plugin can ask, and whether it may |
| `stage.rs` | pages without edges in a plugin: moving, choosing, zooming, arrows |
| `mod.rs` | which are here, their threads, their blocks, their reminders, what they keep |
| `list.rs` | the signed list of plugins by others |
| `window.rs` | adding one, and what it may do |
| `view.rs` | the page, the block, the sidebar, the shelf in Apps |
| `cli.rs` | `sandstone plugin new`, `check` and `guide` |

What a plugin draws is a tree of pieces, in `src/pieces`. Dashboards draw with the same ones.

## What it can never do

- Start a program, open a file, or reach this computer or others at home.
- See a key. Sandstone adds it to the call, to the one service it is for and only in the way it was given for. A redirect
  isn't followed, and when an answer has the key in it, dots are in its place.
- Send somebody to a service it may not ask without the whole address being shown first.
- Draw outside its own place, or put the cursor in a field while somebody writes somewhere else.
- Learn that something exists which it may not read. The answer is the same as for something that isn't there.
- Delete a note for good. It can move one to the Trash, and everything it changes can be undone on the page Agents.
- Open a note, copy, or ask for a key by itself. That needs a press a moment before.
- Say that it is ours. For an id that ends with `.sandstone` only the file inside Sandstone runs.
- Hold up the window. Each works on its own thread, and is stopped when it takes too long.

What it keeps goes to the person's other devices, also when a device doesn't have the plugin. Agents don't see it, and
it is never in a shared space.

## Our own apps

There is only ever one of each app. All of them are made with the kit, in `kit/examples`, and are part of Sandstone: `APPS`
in `src/plug/mod.rs` has them, so they have their place among the apps and in the list of keys, nobody has to add or allow them, and
no other file can take their place. They do nothing that others can't: `App::things` and `put` are the same canvases for
everybody, `.canvas(id)` on a stage brings pointers, live dragging, following and comments, all done by Sandstone (`stage.rs`,
`things.rs`, `beside.rs`, `remarks.rs`), and the plugin never learns who is there.

A plugin says which card is in which column, and `src/apps/lanes.rs` draws and moves them. The boards in notes come through there too.
A note on a board is only its id, so 500 cards are a few thousand letters, and a plugin can't show a note that it may not read.

A list of tasks is only their ids, in the order the plugin wants. `src/apps/tasks.rs` knows what each says and draws it, only those that
show, so 10,000 are as quick to scroll as ten. Ticking, giving a day and dragging to one are done by Sandstone too.

A month is lines such as `20450:-/2:n n1f n20`: the day, the folder, and the notes or tasks of it. `src/apps/calendar/mod.rs` draws them, and moves
one that is dragged before the plugin has heard of it. `redated` in `src/plug/mod.rs` does that for every change of a day, so Undo is
as quick. A plugin only gets names for what is on in other calendars, or their words when it asks for these, and both only with "See your
calendars" allowed. Links, windows and signing in stay in `outside.rs`, `connect.rs` and `ours.rs`.

A table of notes is only a folder and a column to sort by. `src/apps/table.rs` finds the notes that the plugin may read, puts them in order and draws
those that show. It does that again as soon as one changes, before the plugin has heard of it, so nothing of them goes through the box and
20,000 are as quick as 20. A plugin can also give the notes itself, by their ids.

The page of everybody is only a folder and the field that finds them. `src/apps/people.rs` finds, orders and draws them, so names and phones stay out of the box. What belongs
to a note, a file or a folder is Sandstone's and works without the app, in `src/who.rs`: the card under a name, `@` in a note, where somebody comes up, a contacts file, forgetting
somebody, and beginning a project from the last one. Project pages are how a folder looks, in `src/project.rs`.

People are others, so they are allowed by themselves, as "See your people" or "See and change your people". `App::note_level` is asked for every note
that a plugin might see: the page of somebody needs that second yes, and without it a plugin hears no more of it than of a note that isn't there.

An app that can't be made as well or as fast with the kit stays built in, and then there is no plugin of it. New apps are plugins: Habits, Focus, Writing and Exchange rates may do nothing that others can't.

## Ours

Their source is in `kit/examples`. After a change there or in the kit, `kit/build` tests them and puts the files into
`assets/plugins`. The tests fail until that was done.

## The list of plugins by others

`community/plugins.json` is the list, with the SHA-256 of each file we looked at. Before one goes on it:

1. Its source is public, and building it gives a plugin that does the same.
2. It wants nothing that it doesn't need, and says why in words that are true.
3. What it sends goes only to the services it names, and nothing more than it needs to.
4. It doesn't look like it is from somebody else, us included.
5. It has been used for a while, in light and dark and on a phone.

    cargo run --example plugins -- add FILE.wasm https://where.it/is.wasm
    cargo run --example plugins -- bad ID "Why, in a sentence that people will read"
    cargo run --example plugins -- sign plugins.json

The signed file goes online as `releases/plugins.json`. Every copy of Sandstone that has a plugin from the list looks at
it once a day. One that is marked bad is stopped there and says why. "Checked" means that we did the five things above.
It isn't a promise that nothing is wrong with it.
