# Measured

25 December 2026, AMD Ryzen AI 9 HX 370, Linux, `cargo run --profile perf --example measure`, a
1120 x 820 window at scale 2. The computer was also doing other work. These are from the calmest of
several runs; while other builds were running the same numbers were up to four times higher.

A letter is timed from the key arriving to the finished frame: handling the key, the note, layout, text
and paint, on the one thread, by the wall clock. No window is open. **Not included:** what the system adds
before the app hears a key and after it hands over a frame, so this is not finger to screen.

| | 136 words, 20 blocks | 100,070 words, 5,624 blocks |
| --- | --- | --- |
| A letter, at the start | 0.52 ms (95% under 0.69) | 0.48 ms (0.56) |
| A letter, in the middle | 0.50 ms (0.59) | 0.57 ms (0.64) |
| A letter, at the end | 0.54 ms (0.62) | 0.52 ms (0.57) |
| The slowest letter of 900 | 1.8 ms | 0.96 ms |
| Handing the frame to the graphics card, more | 0.15 ms | 0.17 ms |
| Return in the middle | 0.57 ms (0.72) | 0.87 ms (2.3) |
| Backspace joining two blocks | 0.56 ms (0.70) | 0.89 ms (1.3) |
| Open at start: read from SQLite, first frame | 10.4 ms (14.9) | 13.5 ms (14.9) |
| Open from the list, click to frame | 0.97 ms (1.0) | 3.3 ms (4.8) |
| A frame of fast scrolling | not useful, too short | 0.43 ms (0.55) |
| Memory after opening, whole process | 52 MB | 69 MB |

Medians, with the 95% mark in brackets. 300 letters for each place, 40 returns, 12 opens at start, 20 from
the list. "Open at start" leaves out starting the process, the window and the graphics card (setting up
the card alone took about 140 ms in a headless picture).

A frame at 120 Hz is 8.3 ms.

## With Figtree

The table above was measured in Rune's Inter, before the Figtree files were in. The same measurement with
Figtree, twice in a row, medians with the 95% mark in brackets. The computer was busier in the first run.

| 100,070 words | First run | Second run |
| --- | --- | --- |
| A letter, at the start | 1.65 ms (2.9) | 0.81 ms (0.98) |
| A letter, in the middle | 1.07 ms (3.1) | 0.97 ms (1.1) |
| A letter, at the end | 0.93 ms (2.9) | 0.85 ms (0.93) |
| Return in the middle | 1.38 ms (3.4) | 0.88 ms (1.2) |
| Open at start | 17.9 ms (30.6) | 13.9 ms (14.4) |
| Open from the list | 6.9 ms (10.8) | 3.9 ms (5.0) |

A letter in the 136 word note took 0.53 to 0.95 ms. Whether the difference from the first table is the font
or the other work on the computer has not been settled.

## With the sidebar, folders and search

The same day, after the sidebar, the format bar and the `/` menu were in, one run, medians with the 95% mark
in brackets.

| | 136 words | 100,070 words |
| --- | --- | --- |
| A letter, at the start | 0.75 ms (1.1) | 1.03 ms (1.3) |
| A letter, in the middle | 0.62 ms (0.70) | 1.02 ms (1.1) |
| A letter, at the end | 0.72 ms (0.85) | 0.89 ms (1.0) |
| Open at start | 10.5 ms (11.5) | 13.4 ms (14.1) |
| Open from the list | 1.0 ms (1.3) | 4.3 ms (5.3) |

`--library`, 10,000 made-up notes of about 150 words. The words come from a list of 50, so nearly every note
matches, which is harder than real notes.

| 10,000 notes | |
| --- | --- |
| Open at start | 17.5 ms (19.4) |
| A letter in a note | 0.72 ms (1.0) |
| Search, one word, 9,249 notes found | 2.6 ms (2.9) |
| Search, three words, 8,049 notes found | 5.0 ms (6.1) |
| A letter in the search box until the answers are drawn | 10.6 ms (13.7) |
| A frame of scrolling the list | 1.7 ms (2.1) |
| Making all notes ready to search, once, in the background | 176 ms |
| Memory, whole process | 82 MB |

## The way we did not choose

The 100,000 words in one Rune rich text field, `--one-field`:

| | A letter in the middle | First frame |
| --- | --- | --- |
| One field, Rune's own spacing | 3.5 ms (5.4) | 25 ms |
| One field, a gap under each paragraph | 2,179 ms (2,284) | 2,142 ms |

Rune's own `long_note` example at the same revision, 600 KB, a letter in the middle, processor time: one
plain field 0.13 ms; a field for each block with no virtual list 54 ms.

## Saving

`tests/saving.rs` types into the real app in another process at about 12 to 20 keys a second and kills it with SIGKILL,
four times. In one run 15, 7, 1 and 2 of 45 to 62 keys were lost, always the last ones. The
most that can be lost is what was typed in the last second or so.

## Kanban, before and after it was made with the kit

28 December 2026, the same computer, in turns, three runs each, while other programs kept it busy. 500 cards in four columns, one is
dragged to another. Before, Kanban was built in. Since then it is `kit/examples/kanban`, whose board is drawn and moved by Sandstone.

| | Built in | Made with the kit |
| --- | --- | --- |
| Its page is there after | 22 to 29 ms | 32 to 33 ms |
| The same beside 10,000 notes | 17 to 19 ms | 23 to 24 ms |
| A frame while dragging, the middle | 4.0 ms, 5.0 beside 10,000 notes | the same |
| Nine of ten are under | 6.0 to 8.0 ms | 5.0 to 6.7 ms |
| Lies where it was let go after | 10 to 13 ms | 9 to 12 ms |
| The note has its new column after | 10 to 13 ms | 12 to 17 ms |

`cargo test --profile perf --test apps -- --nocapture five_hundred_cards` measures it again.

## Tasks, before and after it was made with the kit

28 December 2026, the same computer, while other programs kept it busy. 10,000 open tasks in 2,000 notes. Before, Tasks was built in.
Since then it is `kit/examples/tasks`, which says what is where, and Sandstone draws it. The two were measured in turns before the last
changes to the kit, and the one made with it eight times more after them, so read the columns as about.

| | Built in | Made with the kit |
| --- | --- | --- |
| Its page is there after | 28 to 39 ms | 60 to 86 ms |
| A frame while scrolling, the middle | 2.0 to 3.7 ms | 1.0 ms |
| Ticked after | 14 to 15 ms | 3 to 6 ms |
| The count above says so after | 15 to 17 ms | 29 to 63 ms |

With 200 tasks the page was there after 10 to 16 ms built in, and 32 to 34 ms with the kit before those changes.
`cargo test --profile perf --test apps -- --nocapture thousands_of_tasks` measures it again.

## Calendar, before and after it was made with the kit

28 December 2026, the same computer. As many notes with a day as open tasks with one, spread over a year. Before, Calendar was built in.
Since then it is `kit/examples/calendar`, which says what is on which day, and Sandstone draws it. The two were measured in turns, five
times each, and this is the middle one, built in and then made with the kit.

| | 300 notes | 5,000 | 20,000 |
| --- | --- | --- | --- |
| The first notes are there after | 12, now 24 ms | 18, now 34 ms | 23, now 71 ms |
| All of a day is there, with its tasks, after | 19, now 24 ms | 23, now 34 ms | 54, now 71 ms |
| A frame, the middle | 1.0, now 1.0 ms | 2.0, now 1.9 ms | 7.0, now 3.0 ms |
| The next month is there after | 11, now 14 ms | 22, now 28 ms | 31, now 29 ms |
| The one before, pressed right after another | 8, now 18 ms | 21, now 33 ms | 25, now 43 ms |
| A frame while dragging, the middle | 2.9, now 2.0 ms | 4.4, now 3.0 ms | 9.0, now 5.0 ms |
| Nine of ten are under | 4.0, now 4.0 ms | 7.0, now 6.0 ms | 13.9, now 8.0 ms |
| Lies where it was let go after | 3.4, now 3.2 ms | 7.7, now 6.9 ms | 12.3, now 11.7 ms |

The built-in one showed notes first and tasks a moment later. Now they come together. A plugin works beside the window, so on a computer
where everything waits for its turn it waits more. Twenty minutes before, with 190 programs waiting for 24 cores, the next month took 26, 77 and 63 ms
built in, and 90, 119 and 102 ms with the kit. A frame and a drag were still as quick or quicker with 5,000 notes and more.
`cargo test --profile perf --test apps -- --nocapture a_year_full` measures it again.

## Table, before and after it was made with the kit

28 December 2026, the same computer, not busy. So many notes, most with a status, a folder and a day. Before, Table was built in. Since then it is
`kit/examples/table`, which says which notes and by which column, and Sandstone puts them in order and draws them. The two were measured
in turns, five times each, and this is the middle one, built in and then made with the kit.

| | 300 notes | 5,000 | 20,000 |
| --- | --- | --- | --- |
| The first row is there after | 10, now 12 ms | 7, now 9 ms | 8, now 11 ms |
| A frame, the middle | 1.0, now 1.0 ms | 1.0, now 1.0 ms | 2.0, now 2.0 ms |
| A frame while scrolling fast, nine of ten are under | 3.0, now 3.0 ms | 4.0, now 4.0 ms | 4.0, now 4.0 ms |
| The slowest while scrolling | 5.0, now 5.0 ms | 5.0, now 5.0 ms | 5.0, now 5.0 ms |
| Sorted by another column after, the middle of seven | 9, now 12 ms | 10, now 14 ms | 13, now 17 ms |
| The slowest of the seven | 12, now 14 ms | 11, now 16 ms | 16, now 20 ms |
| A note with another day is at its new place after | 6, now 7 ms | 7, now 8 ms | 11, now 13 ms |

Sorting takes 4 ms more, because the plugin is asked first. How many notes there are makes no difference to that, as it never has them. For this the
old one also began at the top after sorting. As it was, it stayed at the note it showed first, wherever that went, so there was nothing to measure.
Table has no cells to type in and no columns to drag, neither before nor now.
`cargo test --profile perf --test apps -- --nocapture a_table_of_thousands` measures it again.

## People, before and after it was made with the kit

28 December 2026, the same computer, with other programs on it. Before, People was built in. Since then its page of everybody is
`kit/examples/people`, which says of which folder, and Sandstone puts them in order, searches them and draws them. The two were measured
in turns, seven times each, and this is the middle one, built in and then made with the kit.

| | 50 people in 300 notes | 50 in 5,000 | 50 in 20,000 | 1,000 in 5,000 | 1,000 in 20,000 |
| --- | --- | --- | --- | --- | --- |
| The first row is there after | 8, now 13 ms | 5, now 13 ms | 5, now 11 ms | 5, now 11 ms | 5, now 14 ms |
| A frame, the middle | 1, now 1 ms | 2, now 2 ms | 2, now 2 ms | 2, now 1 ms | 2, now 2 ms |
| The slowest while scrolling fast | 3, now 3 ms | 4, now 4 ms | 3, now 3 ms | 3, now 4 ms | 4, now 4 ms |
| Others are found after a letter | 6, now 7 ms | 6, now 7 ms | 7, now 8 ms | 10, now 10 ms | 10, now 9 ms |
| Somebody with another name is at the new place after | 6, now 6 ms | 6, now 7 ms | 7, now 8 ms | 7, now 7 ms | 8, now 7 ms |

Opening takes 5 to 9 ms more, because the plugin is asked first. That is less than one frame at 60 Hz. It isn't asked for the rest: what is
typed and what changes is worked out in Sandstone, so it is there in the same frame.
`cargo test --profile perf --test apps -- --nocapture a_thousand_people` measures it again.

## Canvas, before and after it was made with the kit

28 December 2026, the same computer, three runs each. 400 things with 400 arrows across each other, one is dragged. Before,
Canvas was built in. Since then it is `kit/examples/canvas`, whose stage is moved by Sandstone.

| | Built in | Made with the kit |
| --- | --- | --- |
| A frame, the middle | 5.2 to 5.4 ms | 5.0 ms |
| Nine of ten are under | 6.9 to 8.1 ms | 7.0 ms |
| After letting go, until it is kept and drawn from what is kept, beside the window | not measured | 100 to 125 ms |

`cargo test --profile perf --test canvas -- --nocapture four_hundred` measures it again. With many programs beside it, it
takes two to three times as long.

## After dashboards and plugins

28 December 2026, `cargo run --profile perf --example measure` in turns with the version of 25 December (9e185f0), while
other programs kept the computer busy. Medians.

| | 136 words, then | now | 100,070 words, then | now |
| --- | --- | --- | --- | --- |
| A letter, in the middle | 0.54 ms | 0.96 ms | 1.0 ms | 1.6 ms |
| Open at start | 10 to 13 ms | 12.5 ms | 14 to 18 ms | 17 to 19 ms |
| Open from the list, until it is drawn | 1.0 ms | 1.8 ms | 5.2 ms | 7.0 ms |
| A frame of fast scrolling | too short | too short | 0.55 ms | 1.1 ms |

A letter costs more because there is more on the screen. A frame at 120 Hz has 8.3 ms.

Opening the longest note took 10.5 ms before this was measured, and the window stood still for 8 of them. Two things:

- To put the page at its top we asked Rune for a distance of 0. For a distance it adds up the exact height of every line
  first, 5 ms for 5,600 of them. We ask for the first line now (`scroll_key_to`). Apps ask only when they aren't at the top.
- The lines were made ready on the thread of the window, 1.4 ms. The thread that reads the note does it now.

The window stands still for 1.7 ms now. The rest of the time the note is being read, and everything else goes on.

## Version 1.0.0

29 December 2026, `cargo run --profile perf --example measure`, and the same with `--library`, while other programs kept the
computer busy. Medians of two to four runs. One more run had 7.3 ms for a letter in the long note, and the three after it did not.

| | |
| --- | --- |
| Search in 10,000 notes, one word | 2.9 to 3.0 ms |
| Search in 10,000 notes, three words | 5.1 to 5.6 ms, 95% under 7.3 to 9.1 |
| A letter in the search box until the answers are drawn | 12.4 to 13.7 ms |
| A letter, 100,070 words, in the middle | 1.5 to 1.6 ms |
| Open that note from the list, until it is drawn | 5.0 to 6.9 ms |
| Memory with that note open, whole process | 121 MB |
| Memory with 10,000 notes, whole process | 137 to 139 MB |
