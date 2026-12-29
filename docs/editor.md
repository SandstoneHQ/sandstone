# How the editor is built, and why

**Decision.** A note is our own list of blocks (`src/doc.rs`). Each block that is near the window is
one Rune text field, in one of Rune's virtual lists. Rune's rich text field is the base for the words
inside a block, and only for that. It is not the base for the whole note.

Checked against Rune `fe9b5cf` (its `dev` branch), December 2026.

## What Rune's rich text gives

`TextEdit` in `rune-edit` holds text, marks (bold, italic, underline, strike, code, link and more) and a
kind for each line (paragraph, heading, bullet, number, quote, code, rule). It is good, and we use nearly
all of it inside a block: the caret, word and line movement, selecting, the input method, marks that
follow edits, the context menu, reading and cleaning HTML from the clipboard, writing HTML.

## Why it isn't the whole note

1. **It can't be made to look like the design.** Its kinds of line are a closed list with no checklist.
   Heading sizes are fixed at 1.5, 1.3 and 1.15 times the text. There is no space between paragraphs, or
   above a heading; only code has it. The design needs all of these.
2. **The way around that is far too slow.** A field can leave a gap under a line (`El::line_widget`), so
   spacing could be faked with one gap for each paragraph. In a note of 100,000 words each letter then
   took 2.2 seconds. The same field without gaps took 3.5 ms, and ours takes 0.6 ms.
3. **Plugins need blocks.** Boards, tables, pictures and drawings sit between paragraphs. In a virtual
   list each is just another row. Inside one text field they would be guests in someone else's layout.
4. **Sync and saving need blocks.** Loro wants a list of blocks with text in each. The same split means
   that typing writes one row to the database, not the note.

Speed alone was not a reason. Rune's own notes on long texts (`research/27-long-note-editing.md`) still
say to use a field for each block because one field was slow. That is out of date: one plain field of
600 KB now takes 0.13 ms a letter. A field for each block *without* a virtual list took 55 ms. So the
virtual list is what makes this fast, not the blocks.

## What it costs us

Rune's selection, undo and arrow keys stop at the edge of a field. These are ours:

- **Moving between blocks.** Left, Right, Up and Down at the edge of a block go to the next one. Up and
  Down keep their column (`arrow`, `cross` in `editor.rs`).
- **Selecting across blocks.** With Shift and the arrows, with the mouse, and with Ctrl A. It is painted
  as a highlight in each block it covers, and typing, deleting, copying and formatting work on it.
- **Splitting and joining** with Return, Backspace and Delete, and pasting several blocks at once.
- **Undo.** One history for the note. Every edit is one kind of step: these blocks became those blocks,
  and the selection was here. Rune's own history is emptied after each change. Typing joins into one step
  until there is a pause of a second, or at the next word after three seconds.

The rule that keeps this simple: a field may change its own text, and `Doc::field_changed` then works out
what happened by comparing with what the block held before. Everything else goes through `Doc::step`.

## Formatting

A selection brings up a dark bar (`format.rs`), and `/` at the start of a word opens a menu of blocks. Both
hang from a highlight that paints nothing, because Rune can say where a highlight ended up once the page
has been laid out. Neither takes the keyboard, so typing goes on under them. Highlighted words are kept as
one fixed colour (`doc::HIGHLIGHT`), since Rune has no mark for them, and leave as `background-color`.

## Folders, the Trash and searching

- A note has one folder or none, and none is the Inbox. The Trash is a time on the note, not a folder, so
  putting it back knows where it was. Nothing empties the Trash yet.
- Pinning and moving write the note's row and leave the time it was edited alone.
- `App::rows` is the list as shown. It is made again only when a note changes places, not for each letter.
- Searching is SQLite's own full text index (FTS5), on the thread with the notes. Accents and capitals are
  taken off first (`words.rs`), and a word is found from its start. A note is put in the index when
  somebody searches, or at the next start, so typing never waits for it.
- The file has a version (`PRAGMA user_version`). Version 1 is upgraded when it is opened, and a file from
  a newer Sandstone is refused, not guessed at.

## Links between notes

A link to a note is a link whose address is `sandstone://note/` and the note's number (`links.rs`). The table
`links` in the notes file says which block links where, for Mentioned in. A link that says exactly the title
is written as `n` and not `a` in a block's marks: reading such a block puts today's title in, so renaming a
note writes nothing in the notes that link to it.

## Pictures

A picture is a block, `Kind::Picture`. Its words are the caption, so undo, saving, searching and copying treat it as
any other block. The kind holds the file's number, its size in pixels and the width it is shown at, which is why a page
has its final height before any picture has been read.

- The files are in the notes file, in `files`, exactly as they came. They never change, and undo and other notes may
  point to the same one, so nothing is deleted while the app runs. `sweep` forgets the ones no note shows at the next
  start. When it meets a picture written by a newer version it deletes nothing.
- A picked picture has the keyboard and no field does. That is `App::picked`, which is not part of the note's selection.
- Rune shrinks pictures on threads of its own and forgets one as soon as nobody holds it. `pictures::Kept` holds the last
  160 MB, and shows a smaller copy while a larger one is on its way.
- Copying puts our own blocks on the clipboard beside the picture, HTML and words, as `application/x-sandstone-blocks`.
- HEIC and AVIF are read by the system: ImageIO on a Mac, `libheif` and `libdav1d` on Linux when they are there.

## Files

`Kind::File` is a block like a picture, and is picked, moved and removed the same way (`Kind::held`). Its words are its name
without the end, so it is searched and renamed like any text, and the end is in the kind. Other apps open a read-only copy in
the `opened` folder beside the notes, which is emptied when Sandstone starts. Names become one plain file name in `files::full`,
and what can run, `files::RUNS`, is never opened, because a note may come from someone else.

## Older versions

The store keeps the note as it was before a write, when the last version is ten minutes old or three blocks or more are about
to go. `versions` has a list of blocks for each, and `old_blocks` has each block once, so a long note with many versions stays
small. The last day keeps all of them, the month before it one an hour, and older ones one a day. `past.rs` shows them: the page gets
`Doc::frozen`, a copy that can't change or be saved, while the note waits with its undo and caret. Restore keeps what is there
as a version and puts the old blocks in as one step of undo.

## Only to read

`App::reads` is true while the page is an older version or the note as a web page (`web.rs`). Both show a `Doc::frozen` copy, so
nothing can change or save it even when a key is missed, and fields are read-only. The web page is the same rows in `Size::Page`.

## Moving parts

`Doc::moving` says what goes along with a block: everything selected, the whole table, or an item with the items under it.
`Doc::carry` moves that as one step of undo, and never above the title or into a table. The handle in the margin
uses `drag.rs`, which also carries notes to folders and never goes through the desktop. The blocks near the pointer are measured, and the nearest edge is where it lands.

## Colours in code

`code.rs` finds comments, strings, numbers, common words and names of functions without knowing the language, and
nobody is asked for it. They are spans over the field, never marks, so they are not saved or copied. Each block is read again
only when its words change, and code over 60 KB stays in one colour.

## Tables

Each cell is a block, `Kind::Cell`, and they follow each other row by row. Undo, marks, links, search, saving and the
selection work in cells because they work on blocks. A cell says how many cells its row has, which one it is, and
whether it is in the first row. The first cell of a first row starts a table, so two tables can touch.

A table must always be whole. Everything that puts blocks in or takes them out goes through `tables.rs` when a cell is
involved, and `tables::whole` completes cells that were cut out of a table. `random_editing_never_breaks_a_table`
checks this after every step.

On the page the whole row is drawn in the place of its first cell, and the places of the others are empty.
Columns are equally wide, so nothing moves while you write.

## Saving

`Store` in `store.rs` is the only way to the notes. SQLite is behind it today and Loro can come in there. It runs on its own thread. A change is written 0.3 s after the last key, and at least once a
second while typing goes on. Only changed blocks are written, in one transaction, and the write is on the
disk when it returns. A write that fails is said at the top of the page, kept, and tried again.

Blocks are kept in order by a number between their neighbours', so adding one doesn't renumber the rest.

Loro will want small edits ("insert this here"), not whole blocks. `Doc::field_changed` is the one place
where typing arrives, so that is where to make them. Undo will also have to change then, so that it takes
back only your own edits.

## What Rune lacks, or got in our way

Rune takes issues, not pull requests. None of these needs our own copy of it today.

- No selection that crosses editable fields. This is the largest part of `editor.rs`.
- No checklist line, no line kinds of our own, no spacing between paragraphs and no heading sizes.
- `El::line_widget` in large numbers makes each key take seconds (above).
- A virtual list has to be a "growth stack" made for chat, which eases rows to new heights. It needs
  `instant_changes()` or the space under the note slides about after an undo.
- A field reports a change (`on_input_change`) after we handled its paste ourselves and moved the caret
  to another block. `Doc::field_changed` ignores reports from a field that doesn't have the keyboard.
- Its built-in Inter comes in three weights only, so the design's 420 and 700 need a font of our own, which is in `assets/fonts`.
- One of its own debug checks is wrong for virtual lists and stops a debug build. `Cargo.toml` turns the
  checks of that one crate off, and `tests/painting.rs` compares its drawing with full repaints instead.
- It changes daily and has no releases. We stay on one revision and move on purpose, with the tests here.

## Not done yet

- Boards and drawings: no such blocks yet.
- Dragging selected text between blocks, and triple click across blocks.
- An empty block inside a selection shows nothing.
- Vim keys.
- Apps, spaces and agents.
- Moving a folder into another one, and dragging folders into order.
