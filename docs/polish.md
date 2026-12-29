# Polish

What was looked at by eye, one round after another, and what came of it. A round ends when its findings are fixed and the
screens they were on have been looked at again. `src/sample.rs` has the scene for every screen; `sandstone --scene NAME --snap
FILE.png --size WxH [--phone]` draws one, and `SANDSTONE_LOOK="moss 24"` draws it in another theme and size of words.

## Before the first release, 28 December 2026

| Round | What was looked at | What came of it |
|---|---|---|
| 1 | Every screen in a usual window, 1280 × 860 | Spacing, words that ended in dots, menus over their edge |
| 2 | Every dark screen beside its light one | Nothing left to fix |
| 3 | Every screen on a phone, 390 × 844 | Account, import, share, files and pictures wrap |
| 4 | Screens on a small phone, 320 × 568 | People, tags, shortcuts and offers scroll or wrap |
| 5 | A tablet, 820 × 1180 | Nothing left to fix |
| 6 | A stricter check of every screen and window for what is cut off or spills | About 27 kinds of findings. Windows had never been checked before |
| 7 | The 28 screens that changed, small phone | Five more, among them an empty page without a word on it |
| 8 | The lowest window, 640 × 440 | One New note button too many |
| 9 | A very wide window, 2560 × 1440 | Nothing left to fix |
| 10 | A phone on its side, 844 × 390 | Nothing left to fix |
| 11 | Nine more themes, eight screens each | The scenes of apps didn't follow the theme. The app always did |
| 12 | The largest words, 28 and 32 points, on a phone | A dashboard example had too little room |
| 13 | Every sentence the app can say, about a thousand | Thirteen were clumsy or had a straight apostrophe |
| 14 | What a screen reader says for every control | Two had no name |
| 15 | How large every control is under a finger | About forty kinds were smaller than 32 points, and fields only took a press in the middle |
| 16 | The security of plugins and dashboards, by a second reader | 24 findings, all fixed, each with a scenario |
| 17 | Every computer window with a field in it, after they changed | Nothing left to fix |
| 18 | Every screen with names of a hundred letters for notes, folders, tags, columns, people and spaces | Long tags ran out of the sidebar, the head of a note and three menus. A long name pushed the words of a task and the name of a project away |
| 19 | The first minutes of somebody new, near full size, on a computer and a phone | A lone word under Calendar |
| 20 | Speed of writing, opening, scrolling and of a board as a plugin, in turns with the version of three days before | Opening a very long note held the window up for 8 ms, and does for 1.7 now, less than before. A letter takes 0.5 ms more than it did, with more on the screen. The numbers of the plugin board were from a build that isn't optimised, and are right now |
| 21 | What the pictures for the landing page showed, and what the app says about keys | In a narrow window the hint for a typed task gives its room to what it understood, not to its keys. A comparison with a very large number goes on in the next line. The window for a key says that we keep no copy, which is exact |

Rounds 6, 14, 15 and 18 are part of the regression tests (EDGE-04 to EDGE-11), so what they found can't come back unseen.
