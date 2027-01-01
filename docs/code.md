# The code

What is in which file, and how the parts work together. It is made with [Rune](https://github.com/anomalyco/rune).

    SANDSTONE_DB=/tmp/try.db cargo run         the app, with notes somewhere else than usual
    cargo run -- --snap light.png --scene light --size 1120x1280 --settle
    cargo run --profile perf --example measure how fast it is, see measured.md

`--snap` draws a picture with no window. The other scenes are at the end of `src/sample.rs`.

| File | What it is |
| --- | --- |
| `src/doc.rs` | the note as a list of blocks: every edit, undo, selecting across blocks |
| `src/edges.rs` | wider and narrower sidebar and list |
| `src/editor.rs` | the page: draws the blocks, turns keys, mouse and clipboard into edits |
| `src/format.rs` | the bar over selected words, the `/` menu, the plus |
| `src/library.rs` | folders, pins, the Trash: what is where, and undoing it |
| `src/details.rs`, `src/tags.rs`, `src/stage.rs` | the line under the title with status, date and tags, and the window with all tags |
| `src/count.rs` | how many copies are in use: one short message a day, what is in it and how to turn it off are in docs/counting.md |
| `src/update.rs`, `packaging/`, `bin/` | keeping an installed copy up to date, and making and releasing versions, see docs/releasing.md |
| `src/links.rs` | links from one note to another, and Mentioned in |
| `src/code.rs` | colours in code blocks |
| `src/seek.rs` | finding words in the open note |
| `src/tables.rs` | tables: cells, rows and columns |
| `src/carry.rs` | moving parts of a note, by the handle or the keyboard |
| `src/web.rs` | a note as a page to read |
| `src/past.rs` | older versions of a note |
| `src/archie.rs` | Archie on the first page: how he is drawn and moves |
| `src/quick.rs` | the quick note, in the app and in its own small window |
| `src/spaces.rs` | Personal and the spaces beside it |
| `src/trash.rs` | deleting for good |
| `src/shelf.rs` | moving folders in the sidebar |
| `src/sections.rs` | titles in the sidebar with folders under them |
| `src/drag.rs` | dragging inside the window |
| `src/files.rs` | files of any kind in a note |
| `src/pictures.rs` | pictures: adding, showing, picking, copying |
| `src/side.rs`, `src/list.rs` | the sidebar and the list of notes |
| `src/popup.rs`, `src/menu.rs` | menus, choosing and naming folders, messages |
| `src/find.rs`, `src/words.rs` | the search box, and how words are matched |
| `src/way.rs` | the way back from a note to where it was opened |
| `src/clip.rs` | blocks to and from HTML and plain text |
| `src/store.rs` | the `Store` interface, SQLite behind it, and the thread that writes |
| `src/actions.rs` | everything the app can do, once: its name, its keys, what it does |
| `src/keys.rs` | which keys were pressed, how they are written, and the ones you changed |
| `src/walk.rs` | going around without a mouse, and the yellow letters |
| `src/shortcuts.rs` | the window with every shortcut, where they are changed |
| `src/vim.rs` | Vim keys in notes: reading them, and doing what they say |
| `src/motion.rs` | lines, moves and text objects, worked out from a note alone |
| `src/app.rs` | the open note, the list, when to save |
| `src/theme.rs` | colours, sizes and spacing from the approved design |
| `src/themes.rs` | every theme and the rules that make its colours, reading themes from files |
| `src/prefs.rs` | what a person chose: themes, the look of the page |
| `src/looks.rs` | the Themes window and the menu behind Aa |
| `src/ui.rs`, `src/over.rs` | controls and windows that are used in more than one place |
| `tools/*.mjs` | copy icons and app logos out of the design |

Why it is built this way is in [editor.md](editor.md).

## Notes in and out

`src/bring/` reads notes from other apps on a thread of its own, one at a time, so 5,000 notes in a file of 600 MB take
about five seconds and 110 MB of memory. Links between notes lead to the new ones. What can't come along is said by name.

| From | What it reads |
|---|---|
| Evernote | `.enex` files, one notebook each |
| Notion | The `.zip` it exports as Markdown and CSV, also with zips in it |
| Obsidian | The folder of a vault, its canvases too |
| Markdown | A folder, a `.zip` or single files, also `.txt` and `.html` |
| Apple Notes | The app itself, on a Mac |

`src/export.rs` writes everything as Markdown with the dates, tags and so on at the top of each file. A test exports,
imports that and compares every letter. Canvases are JSON Canvas files (`src/apps/canvas/open.rs`), which Obsidian opens too. The width of a picture and the columns of a board are not in it.

## Apps

An app is another way to look at the same notes, in `src/apps`. `mod.rs` lists them with what each may do, and `shop.rs`
draws the page where they are added. Removing one never changes a note.

| App | File | What it keeps |
|---|---|---|
| Board | `kit/examples/kanban`, `kanban.rs` and `lanes.rs` | the status and the place of a note, and the columns of a folder |
| Calendar | `kit/examples/calendar` and `calendar/` | the date of a note, and calendars from elsewhere in the table `calendars` |
| Tasks | `kit/examples/tasks` and `tasks.rs` | nothing, it reads the checkboxes in notes |
| Table | `kit/examples/table` and `table.rs` | nothing, it sorts and changes what notes have |
| People | `kit/examples/people`, `people.rs` and `../who.rs` | who somebody is and how to reach them, on their note |
| Canvas | `kit/examples/canvas` and `canvas/` | its own things, in the tables `canvases` and `things` |

All of them are made with the plugin kit, like one that anybody could make, and are part of Sandstone: `plug::APPS` has
them. The page of Canvas is in `kit/examples/canvas`. `src/plug/stage.rs` moves, joins and zooms, so it is as quick as the rest. In `src/apps/canvas`,
`thing.rs` is what can lie on one, `route.rs` finds the way of each arrow, `words.rs` turns lines of text into a drawing
and back, and `view.rs` draws one as a picture, for notes. `shapes.rs` is made by `tools/shapes.mjs`.

The Calendar also shows calendars of Google, Outlook and iCloud by their link. `ics.rs` reads them, with everything about
repeating and time zones that RFC 5545 has. `outside.rs` asks for them, from this device straight to whoever has the
calendar, every 5 minutes while the page is open and every 30 otherwise. The links are secrets, so they aren't synced and
agents don't see them. The other way, `ours.rs` sends the titles and days of notes with a date to our server while there
is a private link to them, and nothing before that.

A board, a month or a drawing can also be a block of a note. `inset.rs` has those. They keep which folder or canvas they
show and nothing else, so the page of the app and the block always say the same.

## Dashboards and plugins

A dashboard is a block with live numbers from a web service or an MCP server, in `src/dash`. It is a few lines of text in
the note, and `docs/dashboards.md` is the whole language. Keys and sign-ins are only in the safe storage of each device.

A plugin adds a page, a block or a command. It runs in a sealed box, in `src/plug`, and does only what the person allowed.
`kit/GUIDE.md` is the manual for making one, on one page that an AI can read too. `docs/plugins.md` says how it works
inside. Both draw with the pieces in `src/pieces`.

    sandstone plugin new water        # a folder with everything in it
    sandstone plugin water.wasm       # add it, and again each time it is built

## Agents

Claude, Codex, Cursor, Copilot and anything else that speaks MCP can use Sandstone, in `src/agents`. An agent starts
`sandstone mcp`, which passes its calls to the open app through a socket beside the notes that only this person's programs
can reach. The page Agents says what each may do, for a space or a folder: Off, Read, Ask me or Change.

| File | What it does |
|---|---|
| `mod.rs` | who is connected, what each may do, the cards that ask, and the list of what they did |
| `acts.rs` | every action, and finding what an agent means |
| `ops.rs` | what a change is made of, so that it can be shown first and undone later |
| `write.rs` | notes as Markdown and back, with the blocks that didn't change left alone |
| `mcp.rs`, `wire.rs` | the protocol, both from 2026-07-28 and before, and the socket |
| `setup.rs` | the one entry in the settings of an agent |
| `view.rs` | how it all looks |

An agent on another machine has a key, made on the same page. With `SANDSTONE_KEY` set, `sandstone mcp` and
`sandstone call notes_read '{"notes":["Plan"]}'` start `sandstone serve` there: Sandstone without a window, with a copy of
only what this agent may see. It syncs as the app does, so an agent reads at once, hears that a change is done when the
server has it, and goes on without a connection. The server checks every change again. Three files have this.

| File | What it does |
|---|---|
| `client.rs` | the program on the other machine: its copy, its connection, and what it tells the agent about them |
| `far.rs` | the person's side: what the server says about these agents, their questions and what they did |
| `key.rs` | the window with the key |

What is off is answered as if it isn't there. Sharing, publishing, paying and deleting for good are not actions at all.
Windows has no socket that Rust can use, so there `near.rs` opens a port that only the same computer reaches, with a secret in a file beside the notes that both ends have to know.

## Keys

| Keys | |
| --- | --- |
| Ctrl N | new note, in the open folder |
| Ctrl \ | hide the sidebar, then the list, then show both |
| / | insert a heading, a list, a quote, code or a line |
| Ctrl Shift H | highlight |
| Ctrl B, I, U, E, Ctrl Shift X | bold, italic, underline, code, strike |
| Ctrl K | search, or with words selected, link them; an address pasted over words does the same |
| Alt Left, Alt Right | back to where you were, and on again; on a Mac Cmd [ and Cmd ] |
| Ctrl and a click | open a link |
| Ctrl Alt 0 to 8 | paragraph, heading (1 and 2), small heading, checklist, list, numbers, quote, code |
| Tab, Shift Tab | deeper and back in a list |
| Ctrl Return | tick a checklist item |
| Ctrl Z, Ctrl Shift Z or Ctrl Y | undo, redo |
| Ctrl Shift V | paste without formatting |

At the start of a paragraph `# `, `### `, `- `, `1. `, `[] `, `> `, three backticks and `---` turn into
the block they stand for.

## Fonts

The app is set in Figtree, under the Open Font License in `assets/fonts/OFL.txt`. The files are those of the
npm package `@fontsource-variable/figtree`, unpacked from WOFF2 and otherwise unchanged: upright and italic,
each in a file for basic Latin and one for the rest of Latin (š, đ, ł, ř). They call themselves "Figtree
Light" and hold every weight, so `families` in `src/app.rs` asks for that name. With a name that isn't found,
the text silently falls back to a font of the system. `--snap letters.png --scene light-letters` shows
letters of both files. There is no Cyrillic in Figtree, so Onest is next in the list. Greek comes from the system.

Notes can also be in Literata (Serif) and IBM Plex Mono (Mono), from `@fontsource-variable/literata` and
`@fontsource/ibm-plex-mono`, under the same licence, whose texts are beside the files. Plex Mono is there in 400 and
700 only: its semibold files carry another family name, so they would never be found.

## Testing

`regression/SCENARIOS.md` lists everything the app must do. `regression/run` plays all of it, in tests and in a real
window on a hidden screen (it needs `sway`, `grim` and `xkbcli`). Run it before every commit. Every new feature and
every fixed bug adds a row.

The tests of syncing run the real server from `../server`, which isn't public, and the Postgres that its `bin/postgres`
starts in Docker. Without that folder they say so and test nothing.
