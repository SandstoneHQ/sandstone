# Test scenarios

Everything Sandstone does, one row for each thing that must keep working. `regression/run` plays them all and
says which passed. Run it before every commit and after every new feature.

- Each row can also be done by hand: do the steps, then compare with what is expected.
- **Checked by** names the automatic checks. `window::` ones use a real window on a hidden screen, with a real mouse and
  keyboard, and leave pictures in `target/regression`. The others run the app without a window.
- A new feature adds rows here first. The run fails when a test has no row, or a row has no test.
- A bug that was fixed gets a row, so it can't come back unseen.
- Codes never change. New rows go at the end of their part.

## What to run, and when

| When | Run | What it plays |
|---|---|---|
| While working on something | `regression/run --changed` | The groups that the changed files can break. It knows which from `GROUPS` in `regression/run` |
| One group, or one scenario | `regression/run VIM` or `regression/run VIM-05` | Only those |
| Before every commit, and after every new feature | `regression/run` | Everything |
| Before a new version goes out | `regression/run --release`, then the two lists at the end by hand | Everything, and the tests again at five hours of the day |

| Group | What it covers | Codes |
|---|---|---|
| Never lose a word | Start, saving, closing, older versions, Trash, updating | SAVE PAST TRASH UPD |
| Writing | Text, formatting, moving parts, tables, pictures, files, code | WRITE FORMAT MOVE TABLE PIC FILE |
| Finding your way | Sidebar, list, folders, sections, the next project, projects, people, the way back, spaces, tags, links, search, quick note | LIB FOLD SEC NEXT PROJ WHO WAY SPACE TAG LINK FIND QUICK |
| Keyboard | Every action, changed keys, Vim | KEY VIM |
| Moving in and out | The first page, notes from other apps, export | HELLO BRING OUT |
| Apps | The page with all of them, Kanban, Calendar, Tasks, reminders, Table, Canvas, and their blocks in notes | APP KAN CAL TASK REM ROWS CV NB |
| Dashboards | Live numbers in a note: the language, services, keys, sign-in, MCP, charts | DASH |
| Plugins | The sealed box, what each may do, adding, removing, the list, blocks, reminders, making one | PLUG |
| Agents | What each may do, asking, undo, connecting | AG |
| Syncing and people | More than one device, sharing, comments, news, no connection | SY SH CM NEW ARR |
| Windows | What is different there | WIN |
| Look | Themes, reading, widths, drawing | LOOK READ EDGE DRAW |

What fails is played once more by itself, because on a busy computer a window can take too long. The run says so each time. Something that is in there often is a fault to find.

A new part of the app gets a code of its own here and in `GROUPS`.

## Start, saving and closing

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| SAVE-01 | Write, close, open again | Ctrl N, type a title and a line, close the window, open the app | The note opens as it was. The desktop shows Sandstone's own name and icon | `window::write_close_reopen` |
| SAVE-02 | The app is killed while typing | Write, then kill the program | At most the last second is lost, and the file opens | `window::killed_while_typing` `saving::a_killed_app_loses_at_most_the_last_second` `saving::child_types_until_killed` |
| SAVE-03 | A whole note comes back | Save a note with every kind of block, open it | The same words, blocks and marks | `saving::everything_comes_back_as_it_was` `saving::marks_and_kinds_survive_the_database` |
| SAVE-04 | Undo is saved | Change, wait, undo, close | The undone version is in the file | `saving::undo_is_saved_too` |
| SAVE-05 | Typing without a pause | Type for longer than a second | It is written at least once a second | `saving::it_saves_while_typing_goes_on` |
| SAVE-06 | A long note, one letter | Type in a note of 2,000 blocks | Only the changed block is written | `saving::only_what_changed_is_written` |
| SAVE-07 | Many blocks put in one place | Add 1,000 blocks between two others | They stay in order after opening again | `saving::a_thousand_blocks_put_in_one_place_stay_in_order` |
| SAVE-08 | Switching notes | Type, click another note, come back | Nothing typed is lost | `saving::notes_open_from_the_list_and_keep_their_changes` |
| SAVE-09 | The disk refuses | Make a write fail | The page says so, keeps the words and tries again | `saving::a_failed_write_is_said_and_tried_again` |
| SAVE-10 | Notes from the first version | Open a version 1 file | All notes are kept | `saving::notes_from_the_first_version_are_kept` |
| SAVE-11 | A file from a newer Sandstone | Open it with this version | It is refused and left as it was | `saving::a_newer_format_is_left_alone` |
| SAVE-12 | Closing while typing | Type and close in the same instant, six times | Every letter is in the file | `window::close_while_typing` |
| SAVE-13 | Whose file it is | Look at the rights of the notes file and those beside it | Only its owner can read them | `saving::only_its_owner_can_read_the_file` |
| SAVE-14 | A new notes file on a slow disk | Make one, and look at how it is written from then on | Its tables are made without waiting for the disk at each of more than twenty steps, so the window comes soon. After that every write waits until it is kept | `unit::store::tests::a_new_file_is_made_quickly_and_then_waits_for_the_disk` |
| SAVE-15 | Write while another note is on its way | Press another note, and write in the one that is still on the page before it is there, then go back | What was written is in the first note, and not in the other | `saving::what_is_written_while_another_note_comes_is_kept` |

## Writing

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| WRITE-01 | A new note | Type a title, Return, type | Title first, then text | `editor::a_note_is_written_from_the_title_down` |
| WRITE-02 | Markdown at the start of a line | Type `#`, `-`, `1.`, `[]`, `>` and a space | A heading, list, number, checklist or quote | `editor::line_starts_become_blocks` `window::markdown_keys` |
| WRITE-03 | Taking a shorthand back | Type `# `, then Backspace | The `#` is there as text | `editor::a_shorthand_can_be_taken_back` |
| WRITE-04 | Splitting and joining | Return in the middle of a line, then Backspace | Two blocks, then one | `editor::return_splits_and_backspace_joins` |
| WRITE-05 | Leaving a list | Return and Backspace on an empty item | One level at a time, then plain text | `editor::return_and_backspace_leave_a_list_one_step_at_a_time` |
| WRITE-06 | After a ticked item | Return after a done item, twice | An item that isn't done, then text | `editor::a_ticked_item_can_be_followed_and_left` |
| WRITE-07 | Ticking | Click a box. Ctrl Return | It turns on and off | `editor::a_checkbox_ticks_with_the_mouse_and_the_keyboard` |
| WRITE-08 | Bold, italic, links | Select words, use the keys | The words get the mark | `editor::bold_italic_and_links` |
| WRITE-09 | Bold for what comes next | Ctrl B with nothing selected, type | Only the new words are bold | `editor::bold_with_nothing_selected_is_for_the_next_words` |
| WRITE-10 | Linking by pasting | Select words, paste an address | The words become a link | `editor::an_address_pasted_over_words_links_them` |
| WRITE-11 | Unsafe addresses | Link to `javascript:` or a file | No link is made | `editor::only_web_and_mail_links_are_made` |
| WRITE-12 | Undo and redo | Type, pause, type, Ctrl Z, Ctrl Shift Z | It goes back a run at a time, and forward again | `editor::typing_is_undone_in_runs_and_redone` `window::undo_and_redo` |
| WRITE-13 | Undo over many blocks | Several edits, undo all | The note is as it was at the start | `editor::undo_goes_back_across_blocks_to_the_start` |
| WRITE-14 | Arrows between blocks | Up and Down at the edge of a block | The caret goes to the next one and skips a rule | `editor::arrows_cross_blocks_and_skip_a_rule` |
| WRITE-15 | Keeping the column | Down through a short line | The caret returns to its column | `editor::down_keeps_its_column_through_a_short_line` |
| WRITE-16 | Typing over a selection | Select over several blocks, type | They are replaced by one | `editor::a_selection_over_blocks_is_typed_over` `editor::the_input_method_types_over_a_selection_too` |
| WRITE-17 | Selecting with Shift | Shift and arrows, there and back | The selection grows and shrinks | `editor::shift_arrows_can_go_back_to_where_they_began` |
| WRITE-18 | Selecting with the mouse | Drag over several blocks | All of them are selected | `editor::the_mouse_selects_across_blocks` |
| WRITE-19 | Copy and paste | Copy several blocks, paste | Blocks and marks are kept | `editor::copy_and_paste_keep_blocks_and_marks` |
| WRITE-20 | Cut | Cut over several blocks | They are gone, and on the clipboard | `editor::cut_takes_a_selection_over_blocks` |
| WRITE-21 | Paste from a web page | Paste HTML | Headings, lists and links stay. Fonts and colours don't | `editor::html_from_elsewhere_becomes_blocks` |
| WRITE-22 | Paste plain text | Paste lines with Markdown | One block for each line | `editor::plain_text_pastes_as_lines_with_their_markdown` |
| WRITE-23 | Code | Type and paste in a code block | Lines and spaces are kept. Two Returns leave it | `editor::code_keeps_its_lines_and_two_returns_leave_it` |
| WRITE-24 | Kind of block by key | Ctrl Alt and a digit | The block changes | `editor::kinds_change_with_ctrl_alt_and_a_digit` |
| WRITE-25 | A line in the same block | Shift Return | No new block | `editor::shift_return_is_a_line_in_the_same_block` |
| WRITE-26 | Numbered lists | Nest items in a numbered list | Counting goes on after them | `editor::numbers_count_past_what_is_nested_in_them` |
| WRITE-27 | Long jumps | Ctrl End in a long note | The caret is in view | `editor::the_caret_is_in_view_after_a_long_jump` |
| WRITE-28 | Anything, in any order | 3,000 random edits. Before a release `tools/random` too, which begins somewhere else every day | Nothing breaks, and undo returns to the start | `editor::random_editing_holds_together` |
| WRITE-33 | Faster than the window | Shift ↓, and a letter, Backspace or Return before the next frame | The key does its thing, and nothing gets selected again after it | `editor::an_answer_that_comes_late_selects_nothing` |
| WRITE-34 | Nobody has the keyboard | The caret is in a text that lost the keyboard: press Delete. Then Esc and Delete | The first brings the keyboard back, the second moves the note to Trash | `pictures::delete_never_takes_the_note_from_under_the_caret` |
| WRITE-29 | Input method | Compose a word and cancel | An unfinished word isn't saved | `editor::a_word_being_composed_is_not_in_the_note_yet` |
| WRITE-30 | Everything else fades | Type a few letters, then move the mouse | Sidebar and list fade, then come back | `library::everything_else_fades_while_writing` |
| WRITE-31 | Colours in code | Type in a code block | Comments, strings, numbers, common words and names of functions get the theme's colours at once. They aren't saved | `editor::colours_in_code_follow_what_is_typed` `unit::code::tests::common_things_in_many_languages` `unit::code::tests::the_words_are_in_order` |
| WRITE-32 | What only looks like code | `--force`, `don't`, an address, half a string | No colour | `unit::code::tests::what_only_looks_like_one_is_left_alone` `unit::code::tests::any_text_gives_parts_in_order_on_whole_letters` |

## Formatting

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| FORMAT-01 | The slash menu | `/`, arrows, Return | The chosen block is inserted | `format::slash_opens_a_menu_and_enter_inserts` |
| FORMAT-02 | Narrowing it | `/he` | Only matching rows | `format::letters_after_the_slash_narrow_the_menu` |
| FORMAT-03 | A slash in a word | Type `and/or` | No menu | `format::a_slash_is_only_a_slash_elsewhere` |
| FORMAT-04 | Closing it | Esc or Backspace | The words stay | `format::escape_and_backspace_close_the_menu_and_keep_the_words` |
| FORMAT-05 | A line from the menu | `/line` after words, then undo | The line goes below, and undo removes it | `format::a_line_goes_below_words_and_undo_takes_the_menu_back_out` |
| FORMAT-06 | The plus | Click + beside an empty line | The same menu | `format::the_plus_beside_an_empty_line_opens_the_menu` |
| FORMAT-07 | The bar over a selection | Select words, press each button | The words change | `format::a_selection_brings_the_bar_and_its_buttons_work` |
| FORMAT-08 | Where the bar is | Select at the top and at the bottom | It is on screen, near the words | `format::the_bar_is_on_screen_and_near_the_words` |
| FORMAT-09 | The bar over many blocks | Select several blocks. Select the title | It works on all. Not for the title alone | `format::the_bar_works_across_blocks_but_not_for_the_title_alone` |
| FORMAT-10 | Link from the bar | Press Link | The address box is beside the words | `format::a_link_from_the_bar_opens_beside_the_words` |
| FORMAT-11 | Copying a highlight | Highlight, copy, paste | The highlight is kept | `format::highlights_survive_the_clipboard` |

## Sidebar, list and folders

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| LIB-01 | Opening a folder | Click a folder | Its notes and those in folders inside it, pinned first | `library::folders_show_what_is_in_them_and_below` |
| LIB-02 | New note in a folder | Open a folder, Ctrl N | The note is in that folder | `library::a_new_note_goes_to_the_open_folder` |
| LIB-03 | New note by mouse | Click the pencil, type | A note is made and saved | `window::mouse_makes_a_note` |
| LIB-04 | Editing an old note | Type in it | It moves to Today | `library::editing_a_note_brings_it_to_today` |
| LIB-05 | To the Trash and back | Move to Trash, Undo | The note is where it was | `library::the_trash_takes_a_note_and_undo_brings_it_back` |
| LIB-06 | Put back | Open the Trash, Put back | It returns to its folder | `library::a_note_goes_back_to_its_folder_from_the_trash` |
| LIB-07 | Messages | Do something with Undo and wait | The message leaves after five seconds | `library::messages_go_away_by_themselves` |
| LIB-08 | Pin and move | Pin, move | The date of editing stays the same | `library::pinning_and_moving_do_not_count_as_editing` |
| LIB-09 | A folder while moving | Move, type a new name, Return | The folder is made and the note is in it | `library::a_folder_can_be_made_while_moving` |
| LIB-10 | Folder menu | Make, rename, colour | The sidebar follows | `library::folders_are_made_renamed_and_coloured` |
| LIB-11 | Removing a folder | Remove a folder with notes | The notes stay | `library::removing_a_folder_keeps_what_was_in_it` |
| LIB-12 | Dragging a note | Drag it onto a folder | It is in that folder | `library::a_note_is_dragged_to_a_folder` `window::drag_to_folder` |
| LIB-13 | Dragging out of the Trash | Drag it onto a folder | It is out of the Trash | `library::a_note_is_dragged_out_of_the_trash` |
| LIB-14 | Menus and the keyboard | Open a menu, close it, type | The keyboard is back in the note | `library::menus_take_the_keyboard_and_give_it_back` |
| LIB-15 | Right-click a note | Right-click one that isn't open | The menu is for that note | `library::right_click_opens_the_menu_of_that_note` |
| LIB-16 | A menu by keyboard | Tab and Return in a menu | The row is chosen | `library::a_menu_works_from_the_keyboard` |
| LIB-17 | After a restart | Close folders and sidebars, restart | They are as they were | `library::folders_and_places_are_there_after_a_restart` |
| LIB-18 | New note with something open | Ctrl N with a menu or search open | It closes and the note opens | `library::a_new_note_closes_what_is_open` |
| LIB-19 | A narrow window | Make the window narrower than 900 | The sidebar becomes a drawer | `library::a_narrow_window_shows_the_sidebar_when_asked` |
| LIB-20 | Any size of window | 700 x 560 and 1920 x 1080 | Nothing overlaps or is cut | `window::small_and_large` |
| LIB-21 | Dates | Look at notes from different days | Today, Yesterday, then dates as people write them | `unit::when::tests::dates_read_as_people_write_them` |
| LIB-22 | The three buttons of a Mac | On a Mac, hide and show the sidebar and the list, open every app and window, make it small, then full screen | Nothing is under the buttons, and in full screen their room is gone. The top of the window moves it, and what is there can still be pressed | `edges::nothing_is_under_the_buttons_of_a_mac` `edges::what_is_beside_the_buttons_of_a_mac_still_works` |
| LIB-23 | Several notes | Ctrl or Cmd and a click, Shift and a click, then move, delete, put back, Undo, Esc | The right ones are chosen, nothing else opens, and all go together with one Undo | `library::several_notes_are_chosen_moved_and_deleted` |
| LIB-24 | Notes and folders together | Choose two notes and a folder, and drag one of them onto another folder | All of them are there, and one Undo brings everything back | `library::notes_and_folders_move_together` |
| LIB-25 | One by one | Choose several in the menu of a note, press others, then Done | Each press adds one or takes it out | `library::notes_are_chosen_one_by_one_from_the_menu` |
| LIB-26 | Every note of the list | Press a note, Ctrl or Cmd and A, then Delete, then Undo. The same key while writing | All of the list is chosen and goes to the Trash with one Undo. While writing it chooses the words | `library::every_note_of_the_list_is_chosen_with_the_keyboard` |
| LIB-27 | A thousand notes at once | Choose 1,300 notes and delete them | They are in the Trash at once, and written down | `library::a_thousand_notes_go_to_the_trash_at_once` |
| LIB-28 | The top of a note | Scroll far down in a long note, open another long one, and go back | Each opens at its title | `library::a_note_opens_at_its_top_wherever_the_last_one_was` |

## Moving folders

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| FOLD-01 | Into another folder | Drag a folder onto one | It is in it, last, and the message has Undo | `shelf::a_folder_goes_into_another` `window::move_a_folder` |
| FOLD-02 | Order | Drag it between two others | A line shows the place and it goes there | `shelf::a_folder_goes_between_others` `window::move_a_folder` |
| FOLD-03 | Level | Under the last folder inside another, move left and right | The line starts further in or out, and it goes there | `shelf::left_and_right_choose_the_level` |
| FOLD-04 | Into itself | Drag a folder onto one inside it | Nothing shows and nothing moves | `shelf::never_into_itself` |
| FOLD-05 | A closed folder | Hold something over it | It opens after a moment. Esc puts everything back | `shelf::a_closed_folder_opens_when_held_over` |
| FOLD-06 | Keyboard | Tab to a folder, Alt Shift and an arrow. Left and Right alone | It goes up, down, in and out. Alone they close and open it | `shelf::the_keyboard_moves_them_too` |
| FOLD-07 | After a restart | 200 moves to the same place, then open the app again | The order is the same | `shelf::places_are_kept` |
| FOLD-08 | Delete with what is in it | From the menu of a folder with folders in it, then Undo | Its folders are gone and its notes are in the Trash. Undo brings back every note and folder as it was | `shelf::a_folder_is_deleted_with_what_is_in_it` |
| FOLD-09 | Several at once | Ctrl or Cmd and a click, Shift and a click, Esc, then delete, or remove and keep the notes | The right ones are chosen and all go together, with one Undo | `shelf::several_folders_are_chosen_and_deleted_together` |
| FOLD-10 | Move several | Drag one of those that are chosen, or put them in a new folder | All of them go there in the same order, with one Undo | `shelf::several_folders_are_moved_together` |
| FOLD-11 | One by one | Choose several in the menu of a folder, press others, then Done | Each press adds one or takes it out. After Done a press opens a folder again | `shelf::folders_are_chosen_one_by_one_from_the_menu` |
| FOLD-12 | Delete a folder in the moment it is opened | On a slow disk, choose a folder and delete it with what is in it before its first note is on the page | The note doesn't come onto the page any more. The first one that is left does | `shelf::a_folder_goes_while_its_note_is_on_the_way` |

## Sections in the sidebar

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| SEC-01 | Make one and fill it | New folder, New section instead. The plus beside its title, the plus over the folders, and New section in Ctrl K | What was typed so far is kept. The first folder is in it, the second in no section | `sections::a_section_is_made_and_filled` |
| SEC-02 | From the menu of a folder | Move to a section: a new one, another one, none, Undo | It goes there, also out of the folder it was in, and back | `sections::a_folder_goes_to_a_section_from_its_menu` |
| SEC-03 | Several folders | Choose two, Move to a section, Undo | Both go in the same order, with one Undo | `sections::several_folders_go_to_a_section_together` |
| SEC-04 | Drag folders | Onto a title, between two of another section, above the first title, into a folder of another section | They land there. One with nothing in it takes them too | `sections::folders_are_dragged_between_sections` |
| SEC-05 | Move a section | Drag its title, Alt Shift and an arrow, its menu, and 120 times to the same place | Its folders come along, and the keyboard stays on it | `sections::a_section_moves_with_its_folders` |
| SEC-06 | A folder by keyboard | Alt Shift and an arrow over a title | It goes from one section to the next | `sections::a_folder_goes_up_and_down_through_sections` |
| SEC-07 | Close and open | Press the title, drop a folder on a closed one, go to a folder in it, Left and Right | Closed it hides its folders and still takes more. Going to one opens it | `sections::a_section_closes_and_opens` |
| SEC-08 | Remove and rename | Remove it, Undo, rename it. Remove a folder with others in it | The folders stay. What comes out of a folder is in the same section | `sections::removing_a_section_keeps_its_folders` |
| SEC-09 | Every folder in a section | Put the last one in, then drag | “Folders” goes from the top, and things still land where the line is | `sections::only_sections_need_no_other_title` |
| SEC-10 | Sections and spaces | Two spaces with sections, take a folder over, remove the space, Undo | Each space shows its own. Without the space every folder is in Personal under its own title. Undo brings all of it back | `sections::each_space_has_its_own` |
| SEC-11 | Close the app and open it | With one of them closed | The same titles and folders, and that one is closed | `sections::they_are_there_the_next_time` |
| SEC-12 | Two devices | Make them, move a folder, remove one on the other device, Undo | Both show the same each time | `syncing::removing_and_undo_reach_everybody` |

## Starting a project from an old one

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| NEXT-01 | The next one | The menu of a folder with folders, tables, tasks and dates in it, Start a new one from this, a name, a last day 200 days from now | All of it is there under the new name. Nothing is ticked, everything is in the first column, and days are as far from the last one as before, on the same weekday when they repeat. Nobody is on it. Links lead to the copies, and the old one is as it was | `starters::a_new_one_is_as_the_old_one_was_before_anybody_began` |
| NEXT-02 | Some of it, without a day | Leave out a note and a folder, no name, no day, then undo | What was left out isn't there, also not what is in that folder. It has the name with a 2, and no days. Undo takes all of it away | `starters::parts_can_stay_behind_and_undo_takes_all_of_it_back` |
| NEXT-03 | Little time | Choose a note in a folder that is left out, type a day that isn't one, then in 5 days | The folder comes along. A day that can't be read isn't taken for none. Nothing begins late, and it stays in order | `starters::choosing_one_in_a_folder_that_stays_brings_the_folder` `starters::days_are_counted_back_from_the_last_one` |

## Projects

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| PROJ-01 | How it goes | Open a folder that is a project, with dates, tasks for a guest, late ones, a board and files | Beside the list of its notes: how many days to go, what is late, what waits for the guest, what comes next in order, the board, files and people. Nothing is there twice, and what there is none of isn't there | `projects::a_project_says_how_it_goes` |
| PROJ-02 | Done from there | Tick a task on the page, open a note from it, go back, open one from the list, go back by the flag over the list | The task is done in its note, and stays until the page is opened again. There is one way back at a time: over the note when it was opened from the page, and the flag when it was opened from the list | `projects::what_is_done_there_is_done_in_the_notes` `way::a_project_has_one_way_back` |
| PROJ-03 | One word | Show as a project in the menu of a folder, Careful, again Careful, Stuck, restart, Show as notes only | The page is there at once. The word is kept, and pressing it again takes it away. As notes only the page is gone, and Projects from the sidebar | `projects::one_word_about_it_is_kept` |
| PROJ-04 | All of them | Projects in the sidebar, open one, G J, delete that folder while its page is open | The next to end is on top and what is over comes last. The page of a folder that went goes with it | `projects::all_of_them_the_next_to_end_on_top` |
| PROJ-05 | On a phone | Open the folder, the line over its notes, something that comes next, then back three times | Notes as with any folder, the page, the note, and the same way back | `projects::on_a_phone_it_is_above_the_notes` |
| PROJ-06 | The next one | Start a new one from a project | It is a project too, without the word about the old one | `projects::the_next_one_is_a_project_too` |

## People

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| WHO-01 | `@` and a name | Type Ask @Rosa Bloom in a note, Enter, go on writing. Later @blo. Remove the app People | The name is a link to a page of her own, which is in People and not in the folder of the note nor in the Inbox. Next time any part of the name finds her. Without the app she is in the Inbox | `who::at_and_a_name_make_somebody` |
| WHO-02 | What is no name | @home, an email address, 3 @ 5, `@` in code, Escape after @Ro, Person from the menu on `/` | No menu, and Enter is a new line. After Escape the rest of the word is left alone. The menu on `/` leads to the same | `who::what_is_no_name_is_left_alone` `unit::who::tests::only_names_become_people` |
| WHO-03 | `@` in a task | @Lu, Enter, friday, Enter. @Vesna as a whole name, Enter. Somebody with a card | Those in the space come first and the task is for them. A whole name needs one Enter. Somebody with a card is linked | `who::in_a_task_it_says_who_it_is_for` |
| WHO-04 | Their page | Open the page of somebody who is in a table, in words, in a list and in tasks. Tick a task, press a line, trash one of the notes, change the name | Tasks are under To do and can be ticked there. Each line stands under its note, and a cell brings its row. A new name is in every line. Nobody comes up in the Trash | `who::their_page_collects_itself` |
| WHO-05 | The card | New person, what they do, phone and email with Tab, Enter, press the phone, press the email, restart, Make it only a note, Undo | Everything is kept while it is typed. A computer copies the number, a phone opens its dialler, and an email opens the mail app | `who::a_card_says_how_to_reach_them` `unit::who::tests::a_number_is_dialled_without_what_is_around_it` `unit::who::tests::a_card_is_written_and_read` |
| WHO-06 | Everybody | Open People, search by trade, by a number without spaces and with a 0 in front, by a name without accents, Enter, choose a folder, New person there | In order of the alphabet, and found by any of it. A folder shows only who is in it, and somebody new is in it too | `who::everybody_is_on_one_page` |
| WHO-07 | From a contacts file | Choose a .vcf from a phone, an old one, a broken one, tick one, Add, Undo | Nobody is ticked at first, and only who is ticked is added. Those that are here already can’t be. Undo puts them in the Trash | `who::only_chosen_contacts_come_from_a_file` `unit::who::vcf::tests::every_kind_of_card_is_read` `unit::who::vcf::tests::a_broken_file_is_nobody` |
| WHO-08 | Forget them everywhere | From the menu of their page, Keep, then again and Forget, while a note with the name is open | It says first how many notes change and what stays. The page is gone from the disk, and every link says somebody | `who::somebody_can_be_forgotten_everywhere` `unit::who::tests::somebody_who_is_forgotten_is_only_somebody` |
| WHO-09 | On a phone | Open People, one of them, the card, back | A button to call and one to write in every row that has them, and the way back leads to People | `who::on_a_phone_they_are_as_near` |
| WHO-10 | The next project | Start a new one from a project that names somebody and has a page of somebody in it | The new one links to the same people, and nobody is there twice | `who::the_next_project_names_the_same_people` |
| WHO-11 | On two devices | Change the phone on one and the email on the other at the same time, then make it only a note | Both changes stay | `syncing::removing_and_undo_reach_everybody` |
| WHO-12 | Out and back in | Export somebody to Markdown and bring the files in | They are a person again, with everything on the card | `moving::everything_goes_out_and_comes_back_the_same` |
| WHO-13 | An agent asks about people | people_read with a word, then a folder is Off | It hears names, cards and lines, and nothing from what is off | `agents::people_come_without_the_lines_that_are_off` |
| WHO-14 | The page follows what happens | With People open, change a name, trash somebody and undo, search, open somebody and come back, trash all of them and undo, go to another workspace | The list is right at once, before the plugin has answered. The words in the search are still there after coming back. With nobody left it says how to begin | `who::the_page_of_everybody_follows_what_happens` |
| WHO-15 | A thousand people | 50 and 1,000 people in 300, 5,000 and 20,000 notes. Open the page, scroll fast, search letter by letter, change a name | As fast as when it was built in, see docs/measured.md | `apps::a_thousand_people_are_as_fast` |

## The way back

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| WAY-01 | From a card and back | Kanban with one folder, scrolled down, open a card, press the arrow with Kanban over the note. Add a new card | The same board, folder and scroll place in the same frame, and the card that was opened has the keyboard. A new card leads back too | `way::a_card_leads_back_to_its_board` |
| WAY-02 | Every app as it was left | The same from another month of Calendar, from Table sorted by another column, from Tasks with the ones that are done, from People with words in the search | Everything is as it was: month, order, filter, words, scroll place, and what was opened has the keyboard | `way::every_app_is_as_it_was_left` |
| WAY-03 | From a canvas | Move over a canvas, open a note on it, go back | The button has the name of the canvas. It shows the same part, and the note on it is still selected | `canvas::a_note_leads_back_to_its_canvas_as_it_was` |
| WAY-04 | From another note | Follow a link far down in a long note, go back and on, press the note under Mentioned in | The button has the title of the note before, and that is at the same line as it was | `way::a_note_leads_back_to_the_one_before` |
| WAY-05 | From the search | Search, go down to the third, Enter, go back, go on | The search is open again with its words and the third one chosen. On from there is the same note | `way::a_search_is_there_again_with_its_words` |
| WAY-06 | From a plugin | A plugin opens a note. Go back. Open it again and remove the plugin | Its page is there at once. Once it is gone nothing leads to it | `plugins::a_note_that_a_plugin_opened_leads_back_to_it` |
| WAY-07 | From what is beside it | Open notes from the list, from the sidebar, and with J and K. Open one from Kanban and then another from the list | There is no button, as the list is still there. The keys go back all the same, and J J J is one step | `way::what_is_beside_the_note_has_no_button` |
| WAY-08 | Several steps | A note, Kanban, a card, a link in it, Tasks. Alt Left four times, Alt Right twice, the buttons at the side of a mouse, then Calendar | Each is there again in order. After going somewhere else there is nothing ahead. On a Mac it is Cmd [ and Cmd ] | `way::several_steps_go_back_and_on` |
| WAY-09 | What is gone | Go back to a board whose folder was removed, to an app that was removed, and to a note in the Trash | The board of all folders, and otherwise the nearest that is still there. No error | `way::what_is_gone_is_passed_over` |
| WAY-10 | Another space | Open a note of another space from People, and go back | The space is the one from before | `way::another_space_comes_back_with_it` |
| WAY-11 | Its keys and other keys | [ and ] in Calendar. Alt Left while writing, without Vim and in each mode of it, in the search, and under a window | The months still move. No letter is written and the caret loses nothing. A window that lies over everything stays | `way::the_keys_collide_with_nothing` |
| WAY-12 | On a phone | From every app, the search, a link and a project, with the arrow and with the gesture of the phone | Both lead to where the note was opened, and the search has its words again. The arrow says where it leads | `way::on_a_phone_the_arrow_and_the_gesture_do_the_same` |

## Without a mouse

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| KEY-01 | One letter, one thing | Esc in a note, then P, T, M, V, R, Delete, U, N | Pin, tag or date, move, older versions, web page, Trash, Undo, new note. In a field and in a note they are letters | `keys::one_letter_does_one_thing` `window::no_mouse` |
| KEY-02 | Stop writing and go on | Esc, open and close a menu, I | Nothing has the keyboard until I, which goes back to where the caret was. Return too | `keys::escape_stops_writing_and_i_goes_on` |
| KEY-03 | From note to note | J, K, Shift G, G G, arrows | The next, the one before, the last, the first | `keys::up_and_down_open_notes` |
| KEY-04 | To the list and the sidebar | H, H, K, Return, L, Return | The list, the sidebar, a place opens, back in the list, and Return on the open note writes | `keys::left_and_right_go_to_the_list_and_the_sidebar` |
| KEY-05 | After G | G and a letter, quickly and slowly | It goes there. What can follow shows after a third of a second, and goes with Esc or by itself | `keys::g_goes_somewhere` `window::no_mouse` |
| KEY-06 | Letters on everything | F and the letters of a button, in a menu too | The button is pressed. On the title or the text you write | `keys::letters_press_anything` `window::no_mouse` |
| KEY-07 | Menus and the web page | J, K in a menu. J, G G in a page | They move along the menu and turn the page. Other letters do nothing in a menu | `keys::menus_and_pages_too` |
| KEY-08 | Every shortcut | ?, choose Notes, search, Ctrl / | All of them, by place and by name. The same keys close the window | `keys::all_shortcuts_in_a_window` |
| KEY-09 | Change a key | Choose a shortcut, press keys: free, taken, for writing, G and another, Esc, Backspace | What lost its keys is named, with Undo. Keys for writing can’t be taken. Put all back works | `keys::a_key_can_be_changed` `unit::keys::tests::a_key_does_one_thing` `window::no_mouse` |
| KEY-10 | A changed key is shown | Change Search and Pin | The sidebar, menus and the search box show the new keys, and the old ones do nothing | `keys::a_changed_key_is_shown_where_it_is_used` |
| KEY-11 | Holding a key | Hold Delete | One note goes | `keys::held_down_it_does_it_once` |
| KEY-12 | Other keyboards | Cyrillic, / with Shift, Caps Lock, a Mac | The same keys work and are written as that computer does | `unit::keys::tests::a_key_is_the_same_on_every_keyboard` `unit::keys::tests::keys_are_written_as_each_computer_does` `unit::keys::tests::letters_never_work_while_writing` |
| KEY-13 | Older versions with a key | V, then other letters, V | They open and close, and nothing changes the note meanwhile | `past::one_key_opens_and_closes_them` |
| KEY-14 | Which way is next | Things beside and below | Beside counts more than close | `unit::walk::tests::beside_counts_more_than_close` `unit::walk::tests::a_row_says_which_note_it_is` |

## Vim keys

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| VIM-01 | Turn it on | ?, Vim, the switch. Or Ctrl K and “vim” | The keys in notes are Vim’s, also after a restart. Until then nothing is different | `vim::it_is_off_until_it_is_turned_on` `window::vim_keys` |
| VIM-02 | Moving | h j k l, w b e, 0 $, f t ; , G g g, { } ( ), %, / ? n N * #, marks | The cursor goes where Vim takes it, over all kinds of text | `vim::moves_go_where_vim_goes` `vim::letters_of_several_characters_are_one` |
| VIM-03 | An operator and a move | d c y g u g U and a move, a word, quotes, brackets or a sentence | It takes what Vim takes, and counts multiply | `vim::operators_take_what_the_move_covers` |
| VIM-04 | Whole lines | dd, yy, p, P, J, V, with counts | A paragraph is a line. It goes and comes back as one | `vim::lines_are_blocks` |
| VIM-05 | Writing | i a I A o O c s, Esc, u, . | What was written is one step back, and `.` writes it again | `vim::writing_starts_and_ends` `window::vim_keys` |
| VIM-06 | Registers and recordings | "a y y, q a … q, 3@a | Named ones keep to themselves. A recording stops at what can’t be done | `vim::registers_and_recordings` |
| VIM-07 | Code | dd, o, p, > < in a block of code | Its lines are lines, and a new one starts where the one above does | `vim::code_has_lines_of_its_own` |
| VIM-08 | Lists | > <, o, Return on a checkbox | Deeper and back, a new item, ticked | `vim::lists_and_checkboxes` |
| VIM-09 | The title | dd, O, p and d G on the title | It is emptied and stays, nothing goes over it, and there is always a line to write in | `vim::the_title_stays_and_nothing_goes_over_it` |
| VIM-10 | Tables | j, dd, p, cc, o in a table | Down stays in the column, dd takes the row, cc the words of a cell. The table stays whole | `vim::tables_go_by_rows_and_stay_whole` |
| VIM-11 | Bold and links | ~, r, d, p, J over bold words | They stay bold | `vim::marks_on_words_go_along` |
| VIM-12 | Copy and paste | y, then paste in another app, and the other way | Both work, and what was copied last is pasted | `vim::the_clipboard_goes_both_ways` `window::vim_keys` |
| VIM-13 | The mouse and other keys | Click, drag, arrows, Ctrl B, Ctrl Z, Ctrl K, : | They work as always. A dragged selection is Visual | `vim::the_mouse_the_arrows_and_other_keys_still_work` |
| VIM-14 | Leaving and coming back | Esc twice, letters, i, a new note, a dead key | Letters are the app’s again. A new note can be written in at once | `vim::escape_leaves_the_text_and_i_goes_back` `window::vim_keys` |
| VIM-15 | Markdown and / while writing | o, then `# `, `- `, / | As without Vim. Esc closes the menu first | `vim::everything_typed_while_writing_is_as_always` |
| VIM-16 | Long notes | gj gk, G, 200G, Ctrl D, Ctrl U | Down as it looks, and the cursor is always in sight | `vim::long_lines_and_long_notes` |
| VIM-17 | Pictures | Return, i, j, x on a picture | Picked, its caption, the next line, removed | `vim::a_picture_is_gone_through_and_named` |
| VIM-18 | Any keys at all | 3000 keys by chance in a note with everything in it | Nothing breaks, and undo brings the first note back | `vim::any_keys_leave_a_note_that_can_be_undone` |
| VIM-19 | The mode is always readable | Write in insert, then a long search, in windows from 640 to 1800 wide | The mode stays clear while the bar fades, and never runs into the folder or the buttons | `vim::the_mode_stays_clear_and_clear_of_the_buttons` |

## Widths of the sidebar and the list

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| EDGE-01 | Drag an edge | Drag the edge of the sidebar and of the list | They follow the mouse, within limits, and are the same the next time | `edges::they_follow_the_mouse` `window::wider_sidebars` |
| EDGE-02 | Double click an edge | Double click | The usual width | `edges::a_double_click_gives_the_usual_width` `window::wider_sidebars` |
| EDGE-03 | Small window | Make both wide, then the window narrow | The page keeps its room, and both are wide again in a wide window | `unit::edges::tests::the_page_is_the_last_to_give_way` `edges::a_small_window_only_borrows_the_room` |
| EDGE-04 | Nothing is cut off on a phone | Every screen and every window there is, at 320, 360 and 412 wide | Words, icons and buttons are whole and stay in their own box, or go on in something that scrolls | `whole::on_a_phone` |
| EDGE-05 | Nothing is cut off in a window | Every screen and every window there is, from the smallest size to a usual one | The same | `whole::in_a_window` |
| EDGE-06 | A new line and what opens on it | New note, Enter, then /, [[, @ with a name, chosen words and a link, at the top and far down, in five sizes | No plus on a phone, where it would hang over the edge. Every menu and bar is whole, and its last row can be reached | `whole::a_new_line_and_what_opens_on_it` |
| EDGE-07 | The clock, the camera and the home bar | Every screen there is, on a phone that keeps room at the top and bottom, upright and on its side | Nothing is in that room. Only what moves goes on under the bar at the bottom | `whole::beside_the_time_and_the_camera_of_a_phone` |
| EDGE-08 | The clock on a tablet | Every screen there is, upright and on its side | The same | `whole::beside_the_time_on_a_tablet` |
| EDGE-09 | Every control has a name | Every screen and window there is, as a screen reader hears it | No button, field or switch is without words | `whole::in_a_window` `whole::on_a_phone` |
| EDGE-10 | Every control fits a finger | Every screen and window there is, on phones | Each is at least 32 points wide and tall. A field takes the press anywhere in its box | `whole::on_a_phone` `whole::beside_the_time_and_the_camera_of_a_phone` |
| EDGE-11 | Very long names | Every screen and window there is, with folders, tags, notes, columns, people and a space that have names of a hundred letters | Each name ends in dots or goes on in the next line. What stands beside it stays whole | `whole::with_long_names_on_a_phone` `whole::with_long_names_in_a_window` |
| EDGE-12 | A hand over what can be pressed | Every screen and window there is, with the mouse over each button, row, box and link | The cursor is a pointing hand | `whole::a_hand_over_what_can_be_pressed` |

## Quick note

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| QUICK-01 | Write one down | Alt Q, two lines, Ctrl Enter | It is in the Inbox, the first line is its title, and the open note has the keyboard again | `quick::saved_without_leaving_the_note` `window::quick_note` |
| QUICK-02 | Close the box | Alt Q, type, Esc, Alt Q | What was typed is still there | `quick::closing_keeps_the_words` |
| QUICK-03 | Close the app | Type in the box and close the app | It is a note in the Inbox | `quick::closing_the_app_makes_a_note` |
| QUICK-04 | In a space | Alt Q while a space is shown | It says so, and the note is in the Inbox of that space | `quick::goes_to_the_space_that_is_shown` |
| QUICK-05 | Nothing typed | Alt Q, Ctrl Enter | No note | `quick::nothing_makes_no_note` |
| QUICK-06 | From another app | `sandstone --quick` while the app runs | A small window. The note is saved and the window goes | `window::quick_note` |
| QUICK-07 | Start the app twice | Start it again while it runs, and after it was killed | The first one comes forward and no second one opens. After a crash it starts | `window::one_copy` |

## Spaces

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| SPACE-01 | The first one | Use the app alone, press Personal at the top of the sidebar, New space, a name | Personal is the only one there, with a word about what spaces are for. The new one opens empty | `spaces::the_first_one_is_made_from_the_top_of_the_sidebar` `window::two_spaces` |
| SPACE-02 | One space | Open a space from the menu at the top | Only its notes, folders, tags and Inbox. The open note changes if it isn't in there | `spaces::one_space_shows_only_its_own` |
| SPACE-03 | Coming back | Open a folder, go to another space, come back | The folder is open again | `spaces::each_is_as_you_left_it` |
| SPACE-04 | New notes and folders | Make them in Everything, in a space and in a folder of a space | They are in Personal, in that space and in the space of the folder | `spaces::new_things_go_where_you_are` |
| SPACE-05 | Move a note to another space | Folder name over the note, choose, Undo | The message names the folder and the space. Undo puts it back. The name of a space finds its places | `spaces::a_note_moves_to_another_space_and_back` |
| SPACE-06 | Places to move to | Open that menu in a space | That space is first | `spaces::the_menu_has_this_space_first` |
| SPACE-07 | Move a folder to another space | Its menu, Undo | All folders and notes in it go too, and come back | `spaces::a_folder_takes_everything_in_it` |
| SPACE-08 | Drag between spaces | A folder between folders of another space, onto its name, and a note onto its name | They land there. The note is in its Inbox | `spaces::things_are_dragged_between_spaces` |
| SPACE-09 | Search in a space | Search, Look in all spaces, open one from the other space | First only this space and how many more there are. Opening one goes to its space | `spaces::searching_starts_in_the_space` |
| SPACE-10 | Switch from the keyboard | Ctrl K, switch and a name | It switches | `spaces::switched_from_the_keyboard` |
| SPACE-11 | Rename and remove | The menu at the top, Personal, Undo | What was in it is in Personal. Undo brings the space back with all of it | `spaces::renamed_and_removed` |
| SPACE-12 | Trash and tags | Delete all and rename a tag in one space | The other space keeps its Trash and its tag | `spaces::trash_and_tags_stay_in_their_space` |
| SPACE-13 | Close and open | Close the app in a space | It opens there, with the same notes | `spaces::they_are_there_the_next_time` `window::two_spaces` |
| SPACE-14 | Numbers | G S and a number, one that is there and one that isn’t | It goes there. The other does nothing | `spaces::a_number_in_the_menu_goes_there` |
| SPACE-15 | A note left behind | A folder is in another space than a note in it, start the app | The note is in the space of its folder, on its board | `spaces::a_note_left_behind_joins_its_folder_the_next_time` |
| SPACE-16 | Remove a space with everything in it | Remove space, Delete everything, Undo. One with a canvas too | It asks first. The notes are in Trash, folders and canvases are gone, nothing is in Personal. Undo brings all of it back | `spaces::removed_with_everything_in_it` `canvas::canvases_go_with_their_space` `syncing::removing_and_undo_reach_everybody` |
| SPACE-17 | Remove a space, and keep what is in it in another | Remove space, another space, Undo. Then an empty one | All of it is there, and that space is open. The empty one goes without a question | `spaces::removed_into_another_space` |
| SPACE-18 | The icon of a space | Change icon: a colour, a picture, a file that is none, the letter again. Rename it | It shows wherever the space does. The file that is none changes nothing. Its new name leaves it | `spaces::a_space_gets_an_icon` `unit::badge::tests::letters_can_be_read_on_every_colour` |
| SPACE-19 | Any picture as an icon | A wide one, a logo with nothing around it, a white one, an SVG, noise | None is cut off, and each can be seen on a light and a dark page. It is small enough to sync | `unit::badge::tests::a_picture_is_whole_and_nothing_shows_through` `unit::badge::tests::the_worst_picture_still_fits` |
| SPACE-20 | The icon on another device | Change it on one, rename the space on the other, the letter again | Both have the same, and the new name leaves it | `syncing::removing_and_undo_reach_everybody` |

## Emptying the Trash

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| TRASH-01 | Delete all | Trash, Delete all, wait | The list is empty at once. Ten seconds later the notes are off the disk | `trash::all_of_it_goes_once_the_message_has_gone` `window::empty_the_trash` |
| TRASH-02 | Undo | Delete all, Undo | All are back and the same one is open | `trash::undo_brings_them_back` |
| TRASH-03 | One note | More, Delete for good, then another, then close the app | The next one opens. Both are gone after closing | `trash::one_goes_and_the_next_opens` |
| TRASH-04 | Other notes | Look for it outside the Trash | It isn't there, and nothing outside the Trash can be deleted | `trash::a_note_outside_the_trash_is_never_deleted` |
| TRASH-05 | After 30 days | Open the app with a note 31 days in the Trash and one 29 days | The first is gone, the second says 1 day left | `trash::after_thirty_days_they_go_by_themselves` `unit::trash::tests::days_are_counted_down` |

## Search

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| FIND-01 | Find and open | Ctrl K, a word, Return | The note opens | `library::search_finds_opens_and_creates` `window::search_finds_and_opens` |
| FIND-02 | Fast hands | Type and press Return at once | It waits for the answer, then opens the right note | `library::enter_waits_for_the_answer` |
| FIND-03 | Words just typed | Type in a note, search for it at once | It is found | `library::search_finds_words_typed_a_moment_ago` `saving::search_finds_words_from_their_start_and_keeps_up` |
| FIND-04 | Folders and commands | Type a folder's name, or a command | It goes there, or does it | `library::search_goes_to_folders_and_runs_commands` |
| FIND-05 | Accents | Search setnja for Šetnja | It is found | `unit::words::tests::accents_and_capitals_do_not_matter` |
| FIND-06 | Order | Search a word in titles and in text | Titles that begin with it come first | `unit::words::tests::titles_that_begin_with_the_word_come_first` |
| FIND-07 | The line below a result | Search a word deep in a note | The line begins at a word near it | `unit::words::tests::the_line_begins_at_a_word_near_the_match` |
| FIND-08 | Find in this note | Ctrl F, some letters, Return, Shift Return | Every place is marked, the one shown now differently, and it says 3 of 14. It begins at the caret and goes round | `seek::ctrl_f_finds_from_the_caret_on_and_goes_round` `window::find_in_note` |
| FIND-09 | Close the bar | Esc, from the bar or the page | The caret is after the words shown last | `seek::escape_leaves_the_caret_where_it_was_found` |
| FIND-10 | Find what is selected | Select a word, Ctrl F | It is in the bar already | `seek::selected_words_are_looked_for` |
| FIND-11 | Write while the bar is open | Change the note, Ctrl G, open another note | The count follows, Ctrl G goes on, and the bar is gone in another note | `seek::what_is_found_follows_the_note` |
| FIND-12 | Far down in a long note | Find a word at the end of 4,000 paragraphs | The page goes there | `seek::a_place_far_down_is_brought_into_view` |
| FIND-13 | Part of a word | Find cad in Façade | Found, without accents or capitals | `unit::words::tests::found_inside_words_too` |
| FIND-14 | Canvases | Search a word that is on a card, a shape, an arrow or in the name of a canvas, and choose it | The canvas opens with that thing selected and in sight. Every word has to be there. Not offered without the app | `canvas::search_finds_canvases_and_what_is_on_them` |
| FIND-15 | Canvases just changed | Search right after writing on one, renaming it and removing it | What is found is as it is now | `canvas::search_keeps_up_with_canvases` |
| FIND-16 | Canvases of other spaces | Search in one space for what is on a canvas of another | “Look in all spaces” says that there is more, and finds it | `canvas::search_offers_canvases_of_other_spaces` |
| FIND-17 | What was found, on a phone | Search a word far into a long line | The line begins shortly before it, so the word is seen | `unit::find::tests::a_line_begins_near_what_was_found` |

## Themes and the page

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| LOOK-01 | All 43 themes | Work out every colour of each | Exactly the colours of the design | `themes::every_theme_has_the_colours_of_the_design` |
| LOOK-02 | Reading | Measure text, quiet text, cursor and messages in each theme | All can be read | `themes::text_reads_in_every_theme` |
| LOOK-03 | Following the computer | Choose for the side in use, then for the other | The first keeps following, the second stops it | `themes::the_theme_follows_the_computer_until_told_not_to` |
| LOOK-04 | A theme by keyboard | Open Themes, type, Return, Escape, type on | The theme is there and the keyboard is back in the note | `themes::a_theme_is_found_shown_and_kept_from_the_keyboard` |
| LOOK-05 | Only looking | Arrows in Themes, then Escape | The old theme stays | `themes::arrows_show_themes_and_escape_leaves_the_old_one` |
| LOOK-06 | A theme by mouse | Press themes, Light, Dark and the switch | Each does what it says | `themes::a_theme_is_chosen_with_the_mouse` `window::themes_in_a_window` |
| LOOK-07 | Your own theme | Three colours, typed | The app wears them at once | `themes::a_theme_is_made_from_three_colours` |
| LOOK-08 | A theme from a file | Ghostty, kitty, Alacritty, iTerm2, Vim, base16 | The right colours | `themes::themes_are_read_from_files_of_other_programs` `themes::a_theme_is_added_from_a_file` |
| LOOK-09 | A file that isn't a theme | Add a letter, odd colours, nothing | It says so and nothing changes | `themes::a_file_without_a_theme_is_refused` |
| LOOK-10 | The page | Typeface, size, width, light or dark behind Aa | The page changes at once | `themes::the_page_changes_its_type_size_and_width` `window::page_settings` |
| LOOK-11 | After a restart | Choose, restart | It looks the same | `themes::looks_are_there_after_a_restart` `window::page_settings` |
| LOOK-12 | Broken settings | Settings with nonsense in them | The app opens with the usual look | `themes::settings_come_back_as_they_were` |
| LOOK-13 | A theme from search | Ctrl K, the name of a theme, Return | It is on | `themes::search_takes_a_theme` |
| LOOK-14 | Bold | Bold words in Sans, Serif and Mono | Bold in all three | `themes::bold_is_bold_in_every_typeface` |
| LOOK-15 | How large words are | Behind Aa: smaller for all notes, larger for a folder, larger still for one note. Open others in and out of the folder. Then back to the folder, then all notes. Ctrl or Cmd with plus, minus and 0 | The nearest one counts, and choosing something wider forgets it. The column keeps its width | `themes::a_size_is_for_everything_a_folder_or_one_note` |
| LOOK-16 | Sizes after a restart | Give a note its own size, restart. Settings with nonsense in them | It is there, and nonsense is left out | `themes::sizes_are_there_after_a_restart` `unit::sizes::tests::sizes_are_kept_and_nonsense_is_left_out` |

## Tags, dates and status

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| TAG-01 | Add a tag by keyboard | + under the title, a word, Return | The tag is on the note once, the keyboard is back in the note | `details::a_tag_is_added_from_the_keyboard` `window::tag_and_date` |
| TAG-02 | How a tag is written | Capitals, spaces, # in front | Small letters, - for spaces, no # | `details::a_tag_is_written_one_way` |
| TAG-03 | Suggestions | Open +, type a letter | Tags you have, the last used first, without those on the note | `details::tags_you_have_are_offered` |
| TAG-04 | The notes of a tag | Press a tag in the sidebar, then New note | Only its notes, and the new note has it | `details::a_tag_shows_its_notes_and_a_new_note_gets_it` |
| TAG-05 | Take a tag off | Press it on the note, Remove, Undo | It goes and comes back | `details::a_tag_comes_off_and_undo_puts_it_back` |
| TAG-06 | Rename a tag, or join two | A new name, then the name of another tag | Every note changes, and Undo puts it back | `details::renaming_a_tag_changes_every_note_and_joins_two` |
| TAG-07 | Remove a tag everywhere | In All tags, then Undo with the window still open | It goes from every note, Undo brings it back with its pin | `details::removing_a_tag_everywhere_can_be_undone` |
| TAG-08 | A hundred tags | Pin one, open another, find one in All tags | The sidebar has six and the open one, All tags finds the rest | `details::the_sidebar_keeps_a_few_tags_and_the_pinned_ones` |
| TAG-09 | Tags in search | Ctrl K, # and a word, or the word alone | The tag opens, or its notes are found | `details::search_finds_tags` |
| TAG-10 | Date and time | Type them, press a day, change the month, remove | The note has exactly that, another day keeps the time | `details::a_date_is_typed_picked_and_removed` `window::tag_and_date` |
| TAG-11 | Dates as people write them | tomorrow, fri, 14 nov, 14/11, 9:30, 2pm | The right day and time, nothing for nonsense | `unit::when::tests::a_day_is_understood_however_it_is_written` `unit::when::tests::a_time_is_understood_however_it_is_written` |
| TAG-12 | Status | Choose another, Undo, Take off the board | The note moves and says where | `details::a_status_moves_and_comes_off_the_board` |
| TAG-13 | Status in another folder | Columns with other names, or a column removed | It keeps its meaning, or goes to the first column | `details::a_status_means_the_same_in_another_folder` |
| TAG-14 | After a restart, and from older files | Tag, date, status and pin, restart. A file from an older version | All there, nothing lost | `details::details_are_there_after_a_restart_and_in_old_files` `window::tag_and_date` |
| TAG-15 | Who a note is for | In a shared space, + and Give it to somebody, choose two. Take everybody off, Undo. Move the note to Personal | Their faces are under the title. Undo brings both back. Who can’t open the note isn’t shown | `people::everybody_comes_off_and_undo_puts_them_back` |

## Links between notes

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| LINK-01 | Start a link | Type `[[` | The last edited notes with their folders, without the open one | `links::two_brackets_offer_the_last_edited_notes` |
| LINK-02 | Find the note | Type a few letters of its title, in any order | The best title first, Return links it, undo gives back what was typed | `links::letters_find_the_title` |
| LINK-03 | Link to a note that isn't there | Type a new title, choose New note | It is made beside the open note, which stays open | `links::a_note_that_is_not_there_can_be_made` |
| LINK-04 | Close the brackets | Type `[[title]]` | A link when there is such a note, otherwise the words stay | `links::closing_brackets_link_only_to_a_note_that_is_there` |
| LINK-05 | Brackets that aren't links | Escape, code | The words stay | `links::escape_code_and_titles_leave_brackets_alone` |
| LINK-06 | From the insert menu | `/`, Link to a note | The menu with notes opens | `links::the_insert_menu_leads_to_it` |
| LINK-07 | Open a link, and Mentioned in | Click the link, then the note it is mentioned in | Each opens. A link that was deleted isn't listed | `links::a_click_opens_the_note_and_it_says_where_it_is_mentioned` `window::link_two_notes` |
| LINK-08 | Rename the linked note | Change its title, go back | The link says the new title, unless its words were changed by hand | `links::a_link_follows_the_title_but_not_when_its_words_are_your_own` `window::link_two_notes` |
| LINK-09 | Search after renaming | Search the new title | The note that links to it is found too | `links::searching_finds_a_note_by_the_new_title_of_its_link` |
| LINK-10 | Ctrl K in a link | Ctrl K, then Escape, Remove or Return | Closes, unlinks, opens the note | `links::ctrl_k_in_a_link_opens_or_removes_it` |
| LINK-11 | Copy a link | Copy and paste a line with a link | It leads to the same note | `links::a_copied_link_still_leads_to_its_note` |
| LINK-12 | A note that is gone | Click a link to a deleted note | It says so | `links::a_link_to_a_deleted_note_says_so` |
| LINK-13 | Addresses of notes | Make one and read it | The same note. Anything else isn't one | `unit::links::tests::an_address_leads_back_to_its_note` |

## Pictures

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| PIC-01 | Paste a picture | Copy a picture, Ctrl V in a line | It goes below the line, writing goes on under it, the list shows it, and it is there after opening again | `pictures::a_pasted_picture_goes_where_the_caret_is_and_is_saved` `window::pictures` |
| PIC-02 | Words that come with a picture | Copy cells in an office app and paste | The words are pasted | `pictures::words_copied_with_a_picture_of_them_are_pasted_as_words` |
| PIC-03 | Add files | `/picture`, choose two | Both go in, one undo takes them out. Closing the window for files adds nothing | `pictures::the_insert_menu_asks_for_files` |
| PIC-04 | Drop files | Drag files over the page and let go | A line shows where they go, and they go there | `pictures::files_dropped_on_a_line_go_below_it` |
| PIC-05 | A file that is no picture | Choose Picture, pick one that can't be shown with a good one beside it | It goes in as a file, and the good one as a picture | `pictures::a_file_that_is_no_picture_goes_in_as_a_file` |
| PIC-06 | Widths | Click a picture, press Wide, Full, Ctrl Z | It changes, stays picked, and undo goes back. A click elsewhere lets it go | `pictures::a_click_picks_it_and_the_bar_changes_its_width` |
| PIC-07 | Captions | Caption in the bar, type, Return | The words are under the picture, and Return goes on below | `pictures::a_caption_is_written_and_left` |
| PIC-08 | Backspace after a picture | Backspace twice, then Undo in the message | The first picks it, the second removes it, Undo brings it back | `pictures::backspace_picks_a_picture_before_it_removes_it` |
| PIC-09 | Undo in the message, late | Remove a picture, type | The message goes, so Undo can't take back the typing instead | `pictures::undo_in_the_message_is_only_for_the_picture` |
| PIC-10 | Arrows | Up and Down past a picture | The picture is picked, then its caption, then the next line | `pictures::arrows_go_through_a_picture` |
| PIC-11 | A picture at the end | Down, type | A new line below it | `pictures::a_picture_that_ends_the_note_can_be_written_below` |
| PIC-12 | Copy a picture | Pick it, Ctrl C, paste here and in another app | Here with its caption, elsewhere the picture itself | `pictures::copying_a_picture_offers_it_to_this_app_and_to_others` |
| PIC-13 | Select over a picture | Select all, copy, delete, paste | It goes and comes back with the words | `pictures::a_selection_over_a_picture_copies_and_deletes_it` |
| PIC-14 | Files no note shows | Remove a picture, close, open | Its file is gone from the notes file. Files still shown stay | `pictures::files_no_note_shows_are_forgotten_at_the_next_start` `window::pictures` |
| PIC-15 | Pictures from a newer version | Open notes with a kind of picture this version can't read | No file is thrown away | `pictures::a_picture_a_newer_version_wrote_keeps_every_file` |
| PIC-16 | The list | Add a picture, remove it | The note's row shows it, then doesn't | `pictures::the_list_says_what_is_in_a_note_with_only_a_picture` |
| PIC-18 | Nothing left to undo | Pick a picture in a new note, press undo or redo, then Delete | The picture stays picked, and then it goes. The note stays | `pictures::undo_with_nothing_left_keeps_the_picture_picked` |
| PIC-17 | Anything, in any order | 3 times 2,000 random edits around pictures | Nothing breaks, and undo returns to the start | `pictures::random_editing_around_pictures_holds_together` |

## Files

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| FILE-01 | Put one in a note | `/file` and choose, drop, or paste one copied from a folder | A box with its name, what it is and its size. The caret goes on below | `files::any_file_goes_in_and_comes_back_the_same` `window::file_in_a_note` |
| FILE-02 | Open it in another app | Open, then the arrow at the top | The app for such files opens a copy that can only be read | `files::opening_hands_over_a_copy_that_cant_be_written` |
| FILE-03 | One that can run | Open a program or a script | It is never run or handed over. The words of a script are shown | `files::programs_are_never_opened` |
| FILE-04 | Save a copy | Save a copy, choose where | The same bytes are there | `files::a_copy_is_saved_where_it_was_asked_for` |
| FILE-05 | Rename | Rename, type, Return | The new name, found by search. What it is stays | `files::a_new_name_keeps_what_it_is` |
| FILE-06 | Remove, copy and move | Trash, Undo, Ctrl X, Ctrl V | It goes and comes back | `files::removing_undoing_and_moving` |
| FILE-07 | Keyboard | Arrows, Backspace below it | The arrows pick it on the way, Backspace picks it first | `files::the_keyboard_picks_it_on_the_way` |
| FILE-08 | Folders and missing files | Drop a folder | A message with its name | `files::a_folder_is_refused_with_its_name` |
| FILE-09 | Names that lead somewhere else | A name with `../` in it | It stays one plain name | `unit::files::tests::a_name_never_leads_to_another_folder` `unit::files::tests::names_and_their_ends` |
| FILE-10 | Sizes | Small and large | Short and right | `unit::files::tests::sizes_are_short` |
| FILE-11 | Nothing left behind | Remove it for good, open the app again | The file leaves the notes file, and copies made for opening are gone | `files::nothing_is_left_behind` |
| FILE-12 | Nothing thrown away | A note with a file, open the app again | The file is still there | `files::a_file_in_a_note_is_never_cleaned_away` `window::file_in_a_note` |
| FILE-13 | Look into a file | Two clicks, Open or Ctrl O on it, then Escape or the cross | What is in it is over the note, and goes again | `see::it_opens_over_the_note_and_goes_again` `window::look_into_files` |
| FILE-14 | Documents of Word and LibreOffice | .docx, .odt | Headings, lists with their numbers, tables, pictures, links, bold and italic | `see::a_document_of_word_and_of_libreoffice` `unit::see::xml::tests::names_attributes_and_words` `unit::see::office::tests::where_a_part_is` |
| FILE-15 | Documents of old Word | .doc | Headings, lists and tables | `see::a_document_of_old_word` |
| FILE-16 | Rich text | .rtf | Words with their marks, lists and tables | `see::rich_text` `unit::see::rtf::tests::words_and_marks_of_rich_text` |
| FILE-17 | Slides and books | .pptx, .odp, .epub | One after the other, in their order | `see::slides_and_books` |
| FILE-18 | Sheets | .xlsx, .xls, .ods, .csv, several sheets in one | Dates, sums and shares look as they do in a sheet. A hidden sheet stays hidden | `see::sheets_new_and_old` `see::sheets_in_one_file_have_tabs` `unit::see::office::tests::numbers_look_as_they_do_in_a_sheet` `unit::see::read::tests::the_sign_between_cells_is_found` `unit::see::tests::columns_are_called_as_in_a_sheet` |
| FILE-19 | Archives, and Pages on a Mac | .zip, .pages | A list of what is in it, or the first page | `see::archives_and_files_of_the_mac` |
| FILE-20 | What it is | Files under another name, or with none | It goes by what is in them | `see::what_it_is_goes_by_what_is_in_it` |
| FILE-21 | Long files | 200,000 lines, End | At once, and only what is on the screen is drawn | `see::a_long_file_is_drawn_a_screen_at_a_time` `unit::see::read::tests::long_lines_are_cut_and_nothing_is_lost` `unit::see::read::tests::numbers_in_front_of_a_list` |
| FILE-22 | PDFs | One of 300 pages, Larger, Fit, End. One with a password, one cut short, one with pieces missing | Pages come as they are needed, sharp at every size, on every device. A password or a broken file is said in words, and the app stays open | `see::pages_come_as_they_are_needed_and_grow` `see::a_pdf_is_drawn_where_the_computer_can` |
| FILE-23 | Sound and film | Space, the button, the line | It plays, stops and goes where it is told | `see::a_recording_plays_and_stops` `unit::see::tests::time_is_short` `window::look_into_files` |
| FILE-24 | One that isn't on this device | Open it before it came | A message, and nothing to press that can't work | `see::a_file_that_is_not_here_says_so` |
| FILE-25 | On a phone | Open one, go back | The whole screen, and the way back closes it | `see::it_takes_the_whole_screen_of_a_phone` |
| FILE-26 | Broken files | Nonsense that begins like a known file | Read or refused, never a crash | `unit::see::read::tests::anything_at_all_is_read_or_refused` `unit::see::xml::tests::anything_at_all_comes_to_an_end` |
| FILE-27 | Too large for the server | Signed in, add a file over 100 MB and a small one. Look on the other device | It says that it isn't synced, the small one comes, and the other device says where the large one is | `syncing::a_file_too_large_for_the_server_stays_where_it_is` |

## Tables

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| TABLE-01 | Make and fill one | `/table`, type, Tab after each cell | Tab goes on, and makes a row after the last cell. Shift Tab goes back. It is there after opening again | `tables::the_insert_menu_makes_one_and_tab_fills_it` `window::table` |
| TABLE-02 | Return in a cell | Return, then again in the last row | The cell below, then the line under the table. Shift Return is a line in the cell | `tables::return_goes_down_and_then_out` |
| TABLE-03 | Arrows | Up and Down into, through and out of a table | The column is kept | `tables::arrows_keep_the_column` |
| TABLE-04 | Rows and columns | The dots beside the row, each line of the menu | Rows and columns come and go, and Undo brings them back | `tables::rows_and_columns_from_the_menu` |
| TABLE-05 | The heading row | Remove it | The next row has the headings. No row can go above them | `tables::the_heading_row_can_go_but_nothing_goes_above_it` |
| TABLE-06 | Backspace | At the start of an empty row, and of an empty table | It goes. A row with words stays | `tables::backspace_takes_an_empty_row_and_an_empty_table` |
| TABLE-07 | Lines beside a table | Backspace under it, Delete above it | Words never run into a cell. An empty line goes | `tables::lines_around_a_table_dont_run_into_it` |
| TABLE-08 | Delete over cells | Select some cells, or from above into the table | The words go, the cells stay | `tables::a_selection_over_cells_empties_them` |
| TABLE-09 | Delete over the whole table | Select from above to below | It goes, and undo brings it back | `tables::a_table_inside_a_longer_selection_goes` |
| TABLE-10 | Copy cells | Copy rows, paste here and elsewhere | A table in both. As text it is a Markdown table | `tables::copying_cells_gives_a_table_here_and_elsewhere` |
| TABLE-11 | Paste a table into cells | Copy from a spreadsheet, paste in the last cell | It fills the cells from there on, with new rows and columns | `tables::a_table_pasted_into_cells_fills_them` |
| TABLE-12 | Paste other things into a cell | Lines, a picture | Lines stay in the cell. A picture goes under the table | `tables::lines_pasted_into_a_cell_stay_in_it_and_the_rest_goes_below` |
| TABLE-13 | Tables from web pages and mail | Paste them | Real tables come as tables, those that lay out a page as lines | `tables::tables_from_web_pages_and_mail` |
| TABLE-14 | Saving and searching | Save a table, search for a word in it | It comes back the same and is found | `tables::a_table_is_saved_and_found` |
| TABLE-15 | Kinds of block | `- `, `/` and Ctrl Alt 1 in a cell | They are only letters, and a cell stays a cell | `tables::kinds_and_shorthands_leave_cells_alone` |
| TABLE-16 | Anything, in any order | 4 times 2,500 random edits | Every table stays whole, the caret is never lost, and undo returns to the start | `tables::random_editing_never_breaks_a_table` |
| TABLE-17 | Headings on the left | The dots beside a row, Headings on the left, add a row above, undo, copy, and back | The first column has the headings and is as wide as its words. As Markdown the row at the top is empty | `tables::headings_go_to_the_left_and_back` |
| TABLE-18 | Facts at the top of a card | A note with facts and words under them, and one with facts only | The list shows the words, and the facts without their names when there are none. A long address goes on in the next line | `tables::facts_leave_the_preview_to_the_words_under_them` |

## Older versions

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| PAST-01 | Look back | The clock in the bar, drag the line or use the arrow keys | The note as it was, what that version added in green, its date beside the line | `past::the_slider_goes_through_them` `window::older_versions` |
| PAST-02 | Go back to one | Restore, then Undo in the message | The note is that version, and then as it was. Both stay as versions | `past::restoring_can_be_undone` |
| PAST-03 | Only to read | Type, paste, delete, format and move lines in an older version | Nothing changes, and the note is as it was after Done | `past::an_older_version_cant_be_changed` |
| PAST-04 | Just typed | Type and open the clock at once, then Done | The words are there and undo still goes back | `past::words_typed_just_before_are_there_after` |
| PAST-05 | Another note | Open another note while looking | It opens to write in, and the first note is unchanged | `past::another_note_ends_it` |
| PAST-06 | A new note | The clock in a note that has no versions | A message says so and the keyboard stays in the note | `past::a_new_note_has_none` |
| PAST-07 | When one is kept | Write now and then, and for a long time | One every ten minutes, of what was there before | `past::one_is_kept_every_ten_minutes` |
| PAST-08 | Much goes at once | Delete several lines | What was there is kept first | `past::much_that_goes_at_once_is_kept_first` |
| PAST-09 | Over the months | 2,880 writes in 40 days | All of the last day, one an hour for a month, then one a day | `past::old_ones_thin_out` |
| PAST-10 | Pictures and files | Remove a file from a note and open the app again | Older versions still have it, until the note is deleted | `past::files_of_older_versions_stay` |
| PAST-11 | Words and dates | Compare two lines, dates of today, yesterday and last year | Whole new words are green. Dates are short | `unit::past::tests::only_new_words_are_marked` `unit::past::tests::dates_in_words` |

## Reading

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| READ-01 | Read as a web page | More, Read as a web page, then Esc or the cross | Only the title, who and when, and the words. Back in the note with the caret and undo as they were | `web::only_the_note_is_there` `window::web_page` |
| READ-02 | Only to read | Type, delete, paste and click boxes on that page | Nothing changes | `web::nothing_changes_it` |
| READ-03 | Keys | Space, Shift Space, arrows, Page Up and Down, Home, End | The page moves | `web::keys_turn_the_page` |
| READ-04 | Links | Click a link on that page | It opens, and a note opens to write in | `web::links_open_with_a_click` |
| READ-05 | Find on that page | Ctrl F, then Esc twice | Words are found. The first Esc closes the bar, the second the page | `web::words_are_found_there_too` |
| READ-06 | Come back | Scroll a long note, read it as a web page, close | The note is where it was | `web::closing_goes_back_to_the_same_place` |
| READ-07 | The bar over a long note | Scroll past the title, then click the title in the bar | A thin line and the title in the bar, and the click goes to the top | `web::the_bar_says_which_note_it_is_once_the_title_is_gone` |
| READ-08 | Another note after scrolling | Scroll down, open another note | It starts at its top | `web::another_note_opens_at_its_top` |

## Moving parts of a note

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| MOVE-01 | Drag a line | Point at a line, drag the dots in the margin | A line shows where it will land, and it goes there. Undo brings it back | `carry::the_handle_takes_a_line_up_and_down` `window::move_a_line` |
| MOVE-02 | Drag several | Select over lines, drag the dots of one | All of them go and stay selected | `carry::everything_selected_goes_together` |
| MOVE-03 | Keyboard | Alt Shift Up and Down | The line goes one place, an item with all that is under it | `carry::an_item_takes_what_is_under_it` |
| MOVE-04 | Tables | Drag one, and drag a line onto one | It goes whole, and nothing lands inside | `carry::a_table_moves_whole_and_nothing_lands_in_one` |
| MOVE-05 | Pictures and files | Drag the picture itself, or pick it and Alt Shift Up | It goes there and stays picked | `carry::a_picture_is_dragged_by_itself` |
| MOVE-06 | Click the dots | One click | The line is selected | `carry::a_click_on_the_handle_selects_the_line` |
| MOVE-08 | Far away | Hold a line at the lower edge of a long note | The page scrolls, and it lands where it is let go | `carry::a_long_note_scrolls_while_a_line_is_dragged` |
| MOVE-09 | Change your mind | Esc while dragging | Nothing moves | `carry::escape_puts_it_back` |
| MOVE-10 | Drag quickly on a busy computer | Move and let go before the window drew again | It lands where it was let go, not where the pointer was before | `carry::a_quick_drop_lands_where_it_was_let_go` `apps::a_card_dropped_quickly_is_where_it_was_let_go` |
| MOVE-07 | Anything, in any order | 2,400 random moves | Nothing is lost, no table breaks, undo returns to the start | `carry::random_moves_lose_nothing` |

## Moving in and out

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| HELLO-01 | The first time | Open Sandstone with no notes | It says hello, with New note and Import notes. Either works, and so does Ctrl N | `moving::an_empty_app_says_hello` `window::first_page` |
| BRING-01 | From Evernote | Import two notebooks with a picture, a file, a table, a checklist, links, tags and a reminder | Each notebook is a folder in From Evernote. Dates, tags, links between notes, pictures and files are there. Encrypted words are named as left out | `moving::an_evernote_notebook_comes_whole` `unit::bring::evernote::tests::files_are_named_as_evernote_names_them` |
| BRING-02 | Tasks, code and a file cut short | Import such an .enex | Tasks are in order and ticked as they were, code is code, and the missing end is named | `moving::evernote_tasks_and_code_and_a_file_cut_short` |
| BRING-03 | From Notion | Import the .zip with zips in it | Pages in pages are folders, databases are folders with their board, properties are tags, dates and columns, links lead to notes | `moving::a_notion_export_keeps_its_pages_and_boards` |
| BRING-04 | From Obsidian | Choose a vault | Links in double brackets lead to notes, pictures show, tags in the words count, a file that no note shows is a note in the folder where it was, and empty folders come too. The vault itself stays as it was | `moving::an_obsidian_vault_keeps_links_tags_and_pictures` |
| BRING-05 | Markdown files | Import a file with every kind of formatting, and links that could run something | It reads as it was meant. Links to scripts and files are only words | `moving::markdown_files_are_read_as_people_write_them` |
| BRING-06 | Undo, and twice | Import, import again, Undo | The second takes the place of the first, whose notes are in the Trash. Undo brings the first back as it was, also on the disk | `moving::an_import_can_be_undone_and_done_twice` |
| BRING-07 | Stop | Import 3,000 notes and press Stop | Nothing is left of it | `moving::stopping_an_import_leaves_nothing` |
| BRING-08 | The wrong file | Choose a file with no notes, and a broken .zip | It says what is wrong and what to choose, and makes no folder | `moving::a_wrong_file_says_what_to_do` |
| BRING-09 | From Apple Notes | On a Mac, press Apple Notes | Folders, pictures and dates are there, and locked notes are named as left out | `apple::apple_notes_come_with_folders_and_pictures` `apple::child_reads_apple_notes` |
| BRING-10 | Import onto a full disk | Import while the disk refuses | It says so. Nothing is left of it, also once there is room again | `saving::an_import_onto_a_full_disk_says_so_and_leaves_nothing` |
| BRING-11 | Canvases of a vault | Import a vault with a .canvas and a broken one, then Undo | Cards, groups, links, colours and arrows are there, and its notes are the notes that came. What could not come is named. Undo takes it away too | `moving::canvases_of_a_vault_come_too` `unit::apps::canvas::open::tests::one_from_obsidian_is_read` `unit::apps::canvas::open::tests::what_is_not_a_canvas_is_said` `unit::apps::canvas::open::tests::colours_go_to_the_nearest` |
| BRING-12 | The system's window for files | In the packed app, import a vault and a few Markdown files, press Cancel once, then export | Each time the system's own window opens. For a vault it takes a folder, for Markdown files several files. Cancel changes nothing | `moving::the_windows_for_files_are_in_the_app` `window::the_window_for_files` |
| BRING-13 | A Mac asks before Apple Notes is read | On a Mac, press Apple Notes for the first time | The Mac asks, and says why Sandstone wants it | `moving::a_mac_is_told_why_apple_notes_is_read` |
| BRING-14 | Again after the folder was removed | Import a vault, remove its folder and another one but keep the notes, import again, Undo | One tree as in the vault, no folders left over, and a folder of their own stays. Undo gives back what was there. The same for an import by an older version | `moving::an_import_again_cleans_up_folders_that_were_scattered` |
| BRING-15 | Again after changes | Write in a note that came, pin one, move one to another folder, colour a folder, change one in the vault, import again | The one that was written in stays beside the new one. The pin, the other folder and the colour stay, and what is new in the vault is there | `moving::an_import_again_keeps_what_was_changed_here` |
| BRING-16 | Another vault | Import two vaults that both have a note called the same | Each has a folder of its own and nothing goes to the Trash | `moving::another_vault_leaves_the_first_alone` |
| BRING-17 | How far it is | Import 2,500 notes and close the window | The bar, the number and the percent go on in the sidebar, and a press opens the window again. At the end it says what came | `moving::an_import_shows_how_far_it_is` |
| BRING-18 | Where importing is | Press the name of the space at the top left, then Import notes | The window for importing opens | `spaces::importing_is_in_the_menu_at_the_top` |
| BRING-19 | How the file is made | Import notes, then Notion, Back, then Evernote. Choose a file and cancel | It says where to press in the other app before it asks for the file. Cancel leaves the steps there | `moving::the_steps_in_the_other_app_come_first` |
| BRING-20 | Relations of Notion | Import a database whose pages name pages of another one, also with brackets in a name, and one that wasn't exported | The names are links to those notes, and the last one to Notion | `moving::relations_of_notion_are_links` |
| BRING-21 | Large files | Import a note with a film of 105 MB and one of 901 MB | The first is in the note, the second is named as left out | `moving::large_files_come_too` |
| BRING-22 | A whole workspace of Notion | Import a .zip with two teamspaces and private pages while a space with the name of one is there already, then import it again and press Undo | Each teamspace is a space, the one that was there is used, private pages are in From Notion in Personal. The board has its columns in order, empty ones too, and the day of the next step is the date. Nothing is there twice | `moving::teamspaces_of_notion_become_spaces` |
| BRING-23 | Undo takes the spaces along | Import two teamspaces, then Undo | No From Notion folder when nothing is in it. After Undo no space, folder or note is left, also on the disk | `moving::spaces_an_import_made_go_with_undo` |
| OUT-01 | Everything out and in again | Export all notes, then import that folder | Every word, mark, list, table, link, tag, date, column, pin and folder is the same. A second export doesn't touch the first | `moving::everything_goes_out_and_comes_back_the_same` |
| OUT-02 | Pictures and files | Export a note with both | They are in Files, linked from the note, the same to the last byte | `moving::pictures_and_files_go_out_and_come_back` |
| OUT-03 | Boards, months and drawings | Export a note with all three | Lists of links to the notes, and the drawing as text that makes it again. Every canvas is a file in Canvases that Obsidian and others open | `moving::boards_months_and_drawings_go_out_as_words` |
| OUT-04 | Canvases out and in again | Export, then import that folder | Everything is where it was, with its logo, colour, arrows and notes, and lines drawn by hand too | `moving::canvases_go_out_and_come_back_the_same` `unit::apps::canvas::open::tests::a_canvas_goes_out_and_comes_back_the_same` |
| OUT-05 | Days and repeats as Obsidian writes them | Export tasks with a day and a repeat, and bring in some from there | The signs of its Tasks are written and read. What is not understood stays in the words | `unit::plan::tests::a_plan_goes_out_in_signs_and_comes_back` `moving::everything_goes_out_and_comes_back_the_same` |

## Apps

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| APP-01 | Open an app | Press an app in the sidebar, then Inbox | Its page is beside the sidebar. Inbox shows the notes again, also when that was open before | `apps::the_sidebar_opens_an_app_and_goes_back_to_notes` `apps::going_to_the_folder_that_was_open_leaves_the_app` |
| APP-02 | Add and remove an app | Apps, Add on Table, Not now, Add again, then Remove in its menu, then Undo | A window says what it may do before it is added. The notes stay. Undo brings it back | `apps::an_app_is_added_and_removed_and_both_can_be_undone` |
| APP-03 | Close and open Sandstone | Add and remove apps, choose a folder in one, start again | The same apps, on the same folder | `apps::the_apps_and_their_folders_are_kept` |
| APP-04 | Keys of apps | G and then K, C, T, P, B | Each opens its page. One that isn't added is offered | `apps::keys_open_apps_and_offer_the_ones_that_are_not_there` |
| APP-05 | The same key in two places | N in Tasks and in the notes, change keys so that two apps share one | The open app decides. Two actions of one app never share a key | `apps::the_same_key_does_what_the_open_app_says` `apps::two_apps_can_have_the_same_key_and_an_app_and_the_notes_too` |
| APP-06 | Type on the page of an app | Letters, Backspace, U | The note behind it stays as it was | `apps::keys_of_an_app_do_not_reach_the_note_behind_it` |
| APP-07 | Narrow and wide windows | Each app at 420, 700 and 1920 | Nothing is outside the window | `apps::every_page_fits_in_a_narrow_window` |
| APP-08 | 10,000 notes in the apps | Open each | A frame is never over 40 ms | `apps::ten_thousand_notes_draw_as_fast` |
| APP-09 | A folder shows its board | Press a folder, then Board, Calendar and Tasks under its name, then Notes. Open Calendar at the side. Remove Kanban | Each shows this folder. Notes leads back to the list. At the side Calendar has every folder again. A removed app isn’t offered | `apps::a_folder_shows_its_board_and_the_way_back` |
| APP-10 | The board of an empty folder | Make a folder, press Board, N, type a name | The card is a note in that folder | `apps::an_empty_folder_starts_with_its_board` |
| APP-11 | A board in a note | On the board of a folder press the three dots, then Put this board in a new note | A note in the folder with the board in it and the caret under it | `apps::a_board_goes_into_a_note` |
| APP-12 | Scroll the notes of a folder | A folder with Board, Calendar and Tasks over many notes | The line is under the buttons, with room between them, and the notes go on under it | `apps::the_line_over_a_scrolled_list_is_under_the_buttons` |
| KAN-01 | What is on a board | A folder, and all folders | Notes with a status, in the columns of the folder. Folders with different columns share the four stages | `apps::a_board_has_the_notes_of_a_folder_with_a_status` |
| KAN-02 | Drag a card | To a place in another column, under the last card, within its column | It is where the line was, and Undo takes it back | `apps::a_card_is_dragged_to_a_place_in_another_column` `apps::a_card_is_dragged_under_the_last_one_and_within_its_column` `window::a_board` |
| KAN-03 | Drag a card to a folder | Onto a folder in the sidebar | It goes there | `apps::a_card_can_still_be_dragged_to_a_folder` |
| KAN-04 | Move between the same cards 120 times | Always to the same place | The order is right every time | `apps::many_moves_between_the_same_two_cards_keep_the_order` |
| KAN-05 | Move a card with keys | Shift with H, J, K and L | It moves and keeps the keyboard | `apps::keys_move_the_card_and_the_keyboard_goes_with_it` |
| KAN-06 | Around a board with keys | H J K L | From card to card, and on to the sidebar and back | `apps::h_j_k_l_go_from_card_to_card_and_on_to_the_sidebar` |
| KAN-07 | New card | New under a column, write | A note in that folder and column | `apps::a_new_card_starts_in_its_column_and_folder` |
| KAN-08 | Open a card | Press it | Its note, and a list that has it | `apps::a_card_opens_its_note_in_a_list_that_has_it` |
| KAN-09 | Change columns | Name, stage, place, a new one | The board changes, other folders don't | `apps::columns_get_a_name_a_stage_a_place_and_company` |
| KAN-10 | Remove a column | One with cards, then all but one | Cards are in the one beside it. Undo brings both back. The last column stays | `apps::a_column_that_goes_leaves_its_cards_beside_it` `apps::the_last_column_stays` |
| KAN-11 | Put a note on the board | Add under the title, Put on the board | It is last in the first column | `apps::a_note_is_put_on_the_board_from_its_own_page` |
| KAN-12 | The cards of one person | Give cards to two people, both from two computers at once. Press a face in the bar, and again | The faces are the same for everybody, and both changes stay. Only the cards of that person show, then all of them. Who left the space is off the cards | `people::a_card_is_given_to_people_and_the_board_shows_one_of_them` |
| KAN-13 | Keep its columns | A folder with one board in it, and all folders with two boards | One board shows with its own columns, and a new card goes there. With more, the usual four, and each board is a press away | `apps::a_board_inside_what_is_shown_keeps_its_columns` |
| KAN-14 | A large board | 500 cards, alone and beside 10,000 notes. Open it, drag one to another column | It is there at once, moves with the hand, and lies where it was let go | `apps::five_hundred_cards_move_as_fast` |
| CAL-01 | Months | Arrows, brackets, Today, T. Look at All notes and come back | The month in the bar is the one on the page, and it is still that one after coming back | `apps::the_calendar_moves_by_months_with_buttons_and_keys` |
| CAL-02 | Drag to another day | A note with a time | The day changes, the time doesn't, and Undo takes it back | `apps::an_entry_is_dragged_to_another_day_and_keeps_its_hour` |
| CAL-03 | New note on a day | Press the number of a day, write | The note has that date | `apps::a_day_starts_a_note_with_that_date` |
| CAL-04 | Choose folders | Turn one off, Show all, Show in the calendar from the menu of a folder | Only the chosen ones are there | `apps::folders_are_hidden_in_the_calendar_and_shown_again` |
| CAL-05 | A day with more than fits | Press 2 more, then a note | All of that day, and the note opens | `apps::a_full_day_lists_the_rest` |
| CAL-06 | Date with a key | D on a card, write tomorrow | The note has the date | `apps::d_sets_the_date_of_the_card_or_the_note` |
| CAL-07 | Repeating events | Every rule of the standard with its own examples, the clocks change, one of many is moved or cancelled | They are on the days they are on in Google | `unit::apps::calendar::ics::tests::what_repeats_falls_on_the_days_that_the_standard_says` `unit::apps::calendar::ics::tests::a_meeting_stays_at_nine_when_the_clocks_change` `unit::apps::calendar::ics::tests::one_of_many_is_moved_changed_or_taken_out` |
| CAL-08 | Odd calendar files | Long lines, quotes, letters from everywhere, then files that are broken or cut off | The words are as they were written. Only what is broken is missing | `unit::apps::calendar::ics::tests::words_people_and_the_room_are_read_as_they_were_written` `unit::apps::calendar::ics::tests::what_is_broken_is_left_out_and_nothing_else` |
| CAL-09 | Add a calendar, make a note from an event | Paste a link, press an event, Make a note, write, look at the calendar, delete the note | The note has the title, day, people and room. It is on its day once. With the note gone the event is back | `calendars::a_calendar_comes_by_its_link_and_an_event_becomes_a_note` `window::another_calendar` |
| CAL-10 | Other calendars after a restart | Rename one, change its colour, turn it off, close, open without a connection | It is as it was, with its events, and nobody was asked again | `calendars::what_a_calendar_said_is_there_the_next_time_without_asking` |
| CAL-11 | A calendar that changes or breaks | Update now when nothing changed, when events moved, when the link is gone, busy or a page | Only what is new is fetched. In trouble the menu says why and since when, and the events stay. Undo brings a removed one back | `calendars::a_calendar_is_asked_only_for_what_is_new_and_trouble_keeps_what_there_was` |
| CAL-12 | A link that isn't a calendar | Nonsense, the page of Google Calendar, a web page, a dead link, offline, a file without end, the same one twice | The window stays, says what to do, and the keyboard is in the field | `calendars::a_link_that_is_no_calendar_says_why_and_stays_in_the_window` |
| CAL-13 | Links as people copy them | webcal, the page to embed, the link to share, the HTML link of Outlook, no https, files and passwords | The right address, or a no | `calendars::links_are_understood_however_they_were_copied` |
| CAL-14 | Our dates in Google | Make a link, look at it as Google does, delete a note on another computer, stop the link | Titles, days and moments are right, and nothing of what is in the notes. Two computers don't send in turns. Stopped, it is gone at once | `calendars::our_dates_are_in_their_calendar_while_there_is_a_link` |
| CAL-15 | Our dates without Plus | Press Your dates elsewhere without an account | It says what it is part of and what it costs, and leads to signing in | `calendars::somebody_without_plus_is_told_what_it_is_part_of` |
| CAL-16 | Tasks in Calendar | Tasks late, today, tomorrow and later, and one that comes back every week. Tick one there and take it back, drag it to another day, Undo, press its words, turn Tasks off at the side | Each is on its day, one that comes back also on the next ones. A box ticks, a press opens the note at the task. Turned off they stay off | `plans::tasks_are_on_their_days_in_the_calendar` |
| CAL-17 | Tasks of a day on a phone | Press the day, press the box of a task | It is ticked and the day stays open | `plans::a_day_on_a_phone_has_its_tasks` |
| CAL-18 | A year full of days | 300, 5,000 and 20,000 notes with a day and as many tasks. Open the page, go from month to month, drag a note to another day | It is there at once, moves with the hand, and the note lies where it was let go | `apps::a_year_full_of_days_is_as_fast` |
| CAL-19 | What was hidden before an update | Hide a folder and Tasks in the Sandstone from before Calendar was made with the kit, update, show the folder, close and open | Both are still hidden after the update, and the folder stays shown | `calendars::what_was_hidden_before_an_update_stays_hidden` |
| TASK-01 | Tick a task | In a note that is open and in one that isn't | It is ticked in the note. It stays in the list until the next time | `apps::a_task_is_ticked_in_its_note` `window::a_task_in_the_window` |
| TASK-02 | Add a task | Write two, then one more with that note open | One note called My tasks has all three | `apps::a_task_without_a_note_goes_to_one_of_its_own` |
| TASK-03 | Whose tasks | Choose a folder, delete a note | Only from that folder, never from the Trash | `apps::tasks_are_those_of_the_chosen_folder_and_never_from_the_trash` |
| TASK-04 | Tick with X | X twice on a task | Ticked and not ticked, and it keeps the keyboard | `apps::x_ticks_the_task_with_the_keyboard` |
| TASK-05 | Add a task onto a full disk | Add while the disk refuses, then make room | It says so. The task is there once | `saving::a_task_added_onto_a_full_disk_is_there_once_and_only_once` |
| TASK-06 | Say when in the line | Type "Clean the oven every friday at 10", look under the line, Return, then undo twice | What was understood shows under it. Return keeps the task with its day and the words are only "Clean the oven". Undo brings the words back | `plans::a_day_is_typed_with_the_task` `unit::plan::tests::the_end_of_a_line_is_understood` |
| TASK-07 | Only words | Type "Watch The Day After Tomorrow", Esc, Return | It stays as typed, without a day | `plans::escape_leaves_the_words_alone` |
| TASK-08 | Old lines and paragraphs | Put the caret at the end of an old task that says tomorrow, and type "Meet tomorrow" in a paragraph | Nothing is offered, and nothing changes | `plans::a_line_from_before_is_not_understood_again` |
| TASK-09 | The window of a task | Ctrl or Cmd Shift D, choose a repeat, type "2 weeks", then Remove all of this and undo | Each is written at once, half a sentence changes nothing, and undo brings it back | `plans::the_window_sets_the_day_and_how_often` `unit::plan::tests::a_field_for_how_often_needs_no_every` |
| TASK-18 | The window of a task in a low window | Open it for a task in the middle of a window 900, 700 and 480 high, with five people to choose from | It is whole inside the window, or scrolls. Nothing hangs out of it | `plans::the_window_is_whole_in_any_window` |
| TASK-10 | A list that comes back | Tick the parts of a task that repeats every day, the last one too, then the task itself | The last part finishes it. It waits for the next day with every part empty, and a copy says the same | `plans::a_list_that_comes_back_is_empty_the_next_time` `unit::plan::tests::a_whole_list_comes_back_empty` |
| TASK-11 | Missed days | Leave one that repeats for weeks | It is there once, for the last day that passed. The next days are right for months, leap years and "after it is done" | `unit::plan::tests::missed_ones_do_not_pile_up` `unit::plan::tests::the_next_days_are_right` |
| TASK-12 | The page by days | Open Tasks with tasks that are late, for today, later and without a day. Tick one that comes back, twice. Add "Order beans tomorrow" | Late, Today, Next 7 days, Later, No day, with parts under their task. It says when it is next, and the second press takes that back | `plans::the_page_goes_by_days` `unit::plan::tests::days_are_said_as_people_say_them` |
| TASK-13 | Drag a task to a day | Drag one onto Tomorrow, one that repeats, one onto No day, one that has none onto Today | The days come up at the bottom while it is held. It goes there, with Undo, and one that repeats keeps its repeat | `plans::a_task_is_dragged_to_another_day` |
| TASK-14 | Let go somewhere else | Drag a task and let go on the page | Nothing changes, and nothing under it is pressed | `plans::a_dragged_task_let_go_elsewhere_stays` |
| TASK-15 | Give it to somebody | Type @ and a name, then add and remove people in the window, five in all | It has their faces. It knows who gave it, unless it is for oneself. Four at most, and it says so | `plans::a_task_is_given_to_somebody` `unit::plan::tests::everybody_ticks_their_own_part` |
| TASK-16 | Only mine | Three tasks for somebody, for oneself and for nobody, then Only mine | What is for somebody else goes | `plans::the_page_can_show_only_mine` |
| TASK-17 | A plan is kept | Save and read every part of it | It is the same | `unit::plan::tests::it_is_kept_as_it_was` |
| TASK-19 | Back from the Trash | Open Tasks, delete a note with tasks, undo, then change the words of one in its note | They go with the note, are back with it, and have the new words the next time | `apps::tasks_come_back_with_their_note` |
| TASK-20 | Ticked just now | Tick one, Shift D for what is done, then hide that | The number of open tasks says so at once. It stays until something else is shown, and then it goes | `apps::what_was_just_ticked_goes_when_something_else_is_shown` |
| TASK-21 | Thousands of tasks | 200, 10,000 in 2,000 notes, 10,000 in as many notes. Open the page, tick one, scroll | It is there at once, ticks at once, and scrolls without a hitch | `apps::thousands_of_tasks_are_as_fast` |
| ROWS-01 | Sort a table | Each column, twice, then O on a day. Look at All notes and come back. Scroll down, change the date of another note, sort again | Up and down. Notes with nothing in the column are last both ways. It is sorted as it was after coming back. What one looks at stays where it is, and another order begins at its top | `apps::a_table_is_sorted_by_any_column_and_back` |
| ROWS-02 | Change a note in the table | Status, date, its name | Both are changed, and the name opens the note | `apps::a_table_changes_the_status_and_the_date_of_a_note` |
| ROWS-03 | An empty folder in the table | New note | It is in that folder | `apps::an_empty_folder_in_the_table_offers_a_note` |
| ROWS-04 | A table of thousands | 300, 5,000 and 20,000 notes. Open the page, sort by each column, scroll, give a note another day | It is there at once, scrolls without a hitch, and the note goes to its new place at once | `apps::a_table_of_thousands_is_as_fast` |
| ROWS-05 | Whose notes are in the table | Show a folder with others in it, then all, rename a note, trash one and undo, open another workspace | The folder and those in it, and only what the open workspace has. A new name is at its new place, what is in the Trash isn’t there, and Undo brings it back | `apps::a_table_has_the_notes_of_what_is_open_and_follows_them` |
| CV-01 | Open a canvas | Canvas in the sidebar | Everything on it is in sight, as large as fits | `canvas::a_canvas_opens_with_everything_in_sight` |
| CV-02 | Add shapes | S, a name, Enter, another name, Enter | Each has its icon or logo, stands beside the one before and is joined to it. A name nobody knows is a plain box | `canvas::a_shape_is_found_by_name_and_joined_to_the_one_before` `canvas::a_name_nobody_knows_becomes_a_plain_box` `canvas::the_shapes_stay_open_when_the_first_one_makes_the_first_canvas` |
| CV-03 | Move a thing | Drag it, undo, redo | Its arrows follow and go around everything. It lines up with the others when it is near | `canvas::a_thing_is_dragged_and_the_arrows_follow` `canvas::a_dragged_thing_lines_up_with_the_others` `window::a_canvas` |
| CV-04 | Move an area | Drag it by its name | Everything in it goes along, the rest stays | `canvas::an_area_takes_what_is_in_it` |
| CV-05 | Draw an arrow | Pull it from an edge to a thing, or to an empty place, or press Connect and then a thing or an empty place | It joins them once. An empty place asks for a shape. Escape stops it | `canvas::an_arrow_is_pulled_from_an_edge` `canvas::an_arrow_to_an_empty_place_asks_what_goes_there` `canvas::connect_waits_for_the_next_press` |
| CV-06 | Change an arrow | Label, dashed, both ways, turn round | It does, and the words stand on it | `canvas::an_arrow_gets_words_dashes_and_another_way` |
| CV-07 | Write on the canvas | Press a shape that is chosen already, or twice at once. A name, the line under it with Tab, a card with many lines | It is written where it stands. A card grows, and is made wider by its corner | `canvas::a_shape_is_renamed_where_it_is` `canvas::a_card_grows_with_its_words` `unit::apps::canvas::thing::tests::a_card_is_as_tall_as_its_words` |
| CV-08 | Colours | Two cards, one colour, undo | Both change, and both change back to their own | `canvas::colours_are_chosen_over_the_card` |
| CV-09 | Notes on a canvas | N, find one, Enter opens it. Then put it in the Trash and delete it | It says In the Trash, and is gone with its arrows when the note is | `canvas::a_note_is_placed_and_opened` `canvas::a_note_in_the_trash_says_so_and_a_deleted_one_goes` |
| CV-10 | Remove things | Backspace, Undo in the bar, Redo, Ctrl Z, and Ctrl Z once more | Its arrows go and come back with it. With nothing left to undo it says so | `canvas::what_is_removed_comes_back` |
| CV-11 | Several at once | Shift and a press, Shift and a box, Ctrl A, Ctrl D | All of them are selected, and copies are joined to each other | `canvas::several_are_chosen_with_shift_a_box_or_a_key` |
| CV-12 | Copy and paste | Two things to another canvas, twice. Words and lines from another app | Things stay things. Words are a card, lines with arrows a drawing | `canvas::copy_and_paste_go_to_another_canvas_and_to_other_apps` |
| CV-13 | Draw by hand | D, then a circle | The line is smooth and kept. Only the line can be pressed, not what is in it | `canvas::drawing_by_hand_is_kept` `unit::apps::canvas::hand::tests::a_drawn_line_keeps_its_shape_with_fewer_points` |
| CV-14 | Look around | Wheel, Ctrl and wheel, 0 | The page moves, grows around the mouse, and all of it is back | `canvas::the_page_moves_with_the_wheel_and_grows_around_the_mouse` |
| CV-15 | Without a mouse | H J K L, Shift with them, S, A, Z, Enter | From thing to thing and on to the sidebar. Everything can be made and moved | `canvas::keys_go_from_thing_to_thing_and_push_them` `canvas::everything_can_be_done_without_a_mouse` |
| CV-16 | Text and canvas | Write it as text, Add, Copy as text, undo | The lines are a drawing and the drawing is the same lines | `canvas::text_becomes_a_canvas_and_a_canvas_becomes_text` `unit::apps::canvas::words::tests::lines_become_shapes_arrows_and_areas` `unit::apps::canvas::words::tests::names_get_their_shape` `unit::apps::canvas::words::tests::nothing_that_was_laid_out_covers_something_else` `unit::apps::canvas::words::tests::text_comes_back_as_it_was_meant` `unit::apps::canvas::words::tests::two_with_the_same_name_stay_two` |
| CV-17 | Several canvases | New, rename, another one, remove, Undo | Each has its own things. The removed one comes back whole | `canvas::canvases_are_made_renamed_removed_and_brought_back` |
| CV-18 | Canvases and spaces | Remove a space with one in it, Undo | It is in Personal, and then back | `canvas::canvases_go_with_their_space` |
| CV-19 | Close and open Sandstone | Write on a first canvas, start again | It is there. No canvas is made before the first change | `canvas::the_same_canvas_is_there_after_a_restart` `unit::apps::canvas::thing::tests::a_thing_reads_back_as_it_was_written` |
| CV-20 | Narrow and wide windows | 420, 700 and 1920 | The tools, the bar over a thing and the shapes are inside the window | `canvas::it_fits_in_every_window` |
| CV-21 | 400 things with 400 arrows | Drag one | A frame takes less than 40 ms on average | `canvas::four_hundred_things_move_as_fast` |
| CV-22 | The way an arrow goes | Things in a row, above each other, in the way, two arrows between the same two | Straight when it can be, else around everything, with round corners. Two arrows are beside each other | `unit::apps::canvas::route::tests::an_arrow_is_straight_between_things_that_face_each_other` `unit::apps::canvas::route::tests::an_arrow_goes_around_what_is_in_the_way` `unit::apps::canvas::route::tests::an_arrow_goes_over_what_stands_in_a_row` `unit::apps::canvas::route::tests::going_around_one_thing_does_not_lead_through_the_next` `unit::apps::canvas::route::tests::what_goes_out_and_what_comes_in_are_apart` `unit::apps::canvas::route::tests::corners_are_round_and_the_ends_stay` `unit::apps::canvas::route::tests::an_arrow_to_nothing_or_to_itself_is_not_drawn` |
| CV-23 | Odd text | Empty names, only arrows, unclosed brackets, very long lines | Nothing breaks | `unit::apps::canvas::words::tests::odd_lines_do_no_harm` |
| CV-24 | Front and back | Choose a card, `.`, then `,` | It is over everything, then under everything, and stays chosen | `canvas::a_thing_goes_to_the_front_and_to_the_back` |
| CV-25 | Undo on several canvases | Write on one, remove something on another, go back and undo, go to the other and undo | Each canvas undoes only what was done on it | `canvas::each_canvas_has_its_own_undo` |
| CV-26 | Close right after a word | Write on a card and close the window at once | The word is there the next time | `canvas::the_last_words_are_kept_when_the_app_is_closed` |
| CV-27 | Other keys for Canvas | Give Add a card another key in the shortcuts window | The new key adds a card, the old one doesn't | `canvas::the_keys_of_canvas_can_be_others` |
| CV-28 | Canvas is there from the start | Look at Apps and at the plugins, then open the file of Canvas as if it came from somebody else | Canvas is one of the apps and in no list of added plugins, and nothing can be put in its place | `plugins::canvas_is_a_plugin_that_nobody_adds` |
| CV-29 | Moves one after another | Move a shape 24 times, each at once after the last | Every move counts, also when the app is still at work on the one before | `canvas::moves_that_follow_each_other_all_count` |
| CV-30 | Return right after a letter | Name a shape twelve times, with Return at once | Every letter is there | `canvas::the_last_letter_counts_when_return_comes_at_once` |
| NB-01 | Put a board in a note | In a note of a folder, write / board and press Enter. Write on | The board of that folder, and the words go on under it. Undo takes it out | `inset::slash_puts_a_board_of_the_folder_in_the_note` |
| NB-02 | Find the three blocks | / and cards, month or diagram | Kanban, Calendar and Canvas | `inset::slash_finds_each_of_the_three_by_other_words` |
| NB-03 | A board after words | /kanban at the end of a line | The line stays and the board is under it | `inset::a_board_goes_under_a_line_that_has_words` |
| NB-04 | Close and open the note | With a board in it | The board is there, of the same folder | `inset::a_block_is_there_after_the_note_was_closed` |
| NB-05 | Read the board | Of a folder with columns of its own, then press a card | Its own columns and only its notes. The card opens | `inset::a_board_has_the_columns_of_its_folder_and_opens_notes` |
| NB-06 | Move a card in a note | Drag it to another column, then Undo | The status changes and comes back. The words of the note are as they were | `inset::a_card_moves_to_another_column_inside_the_note` `window::a_board_in_a_note` |
| NB-07 | Put a note on the board | Drag it from the list beside it | It gets the status of that column | `inset::a_note_from_the_list_goes_onto_the_board` |
| NB-08 | Two boards at once | Kanban shows another folder than the note | Each keeps its folder | `inset::the_page_of_kanban_keeps_its_folder_when_a_card_moves_in_a_note` |
| NB-09 | New card in a note | New in the first column | A note in that folder with that status | `inset::new_on_the_board_makes_a_note_in_its_folder` |
| NB-10 | Another folder | Press the name, choose one, Undo | The board of that folder, then the one before | `inset::the_name_chooses_another_folder_and_undo_brings_it_back` |
| NB-11 | Open the app | Open in the head of the block | Kanban with the same folder | `inset::open_goes_to_the_app_on_the_same_folder` |
| NB-12 | A month in a note | Turn it two months on and back | Only the block turns, Calendar stays | `inset::a_month_shows_its_folder_and_turns_by_itself` |
| NB-13 | Another day in a note | Drag a note to the day beside it | It has that day and the same time | `inset::a_dated_note_moves_to_another_day_inside_the_note` |
| NB-14 | New note on a day | Press the number of a day in the block | A note in the folder of the block with that date | `inset::a_day_makes_a_note_in_the_folder_of_the_month` |
| NB-15 | A drawing in a note | Choose a canvas, then Open | It is drawn whole, and opens in Canvas | `inset::a_canvas_is_read_and_shown_and_opens` |
| NB-16 | A new drawing | Draw, make something, go back to the note | A canvas named after the note, and the note shows it | `inset::a_new_drawing_is_made_when_somebody_draws` |
| NB-17 | Another drawing | Press the name, choose one, then New canvas | Every canvas is there. The new one opens empty | `inset::the_menu_of_a_drawing_has_every_canvas_and_a_new_one` |
| NB-18 | Remove a block with the keys | Right from the line before, Backspace, Undo | Picked, gone, back | `inset::a_block_is_picked_removed_and_brought_back_with_the_keys` |
| NB-19 | Past a block with the keys | Down when it is picked. Enter when it is picked | The line under it. A new line under it | `inset::arrows_step_over_a_block_and_return_writes_under_it` |
| NB-20 | Copy a block | Pick it, copy, paste further down | The same block twice. Other apps get its name | `inset::a_block_is_copied_and_pasted` |
| NB-21 | The app was removed | Open a note with its block, Add it | It says which app it needs. After adding, the note is still open and has the board | `inset::a_block_whose_app_is_gone_offers_it` |
| NB-22 | The folder was deleted | Open a note with its board | It says so, and another folder can be chosen | `inset::a_block_whose_folder_is_gone_says_so` |
| NB-23 | Read as a web page | With a board in the note | The board is there, without New, Open or the menu | `inset::a_reader_sees_a_board_without_what_changes_it` |
| NB-24 | Move a block | Alt Shift Up when it is picked | It is over the line before | `inset::a_block_moves_like_any_other` |
| NB-25 | A block on the disk | Write each kind and read it back | The same. What nobody knows is a line of text | `unit::apps::inset::tests::a_block_reads_back_as_it_was_written` |

## Reminders

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| REM-01 | When they come | Tasks for today with an hour, without one, with an hour that has passed, and for tomorrow | One with an hour comes then. The others come together at 9 in the morning, with how many are late. What has passed isn't said | `reminders::a_task_with_an_hour_comes_then_and_the_others_in_the_morning` |
| REM-02 | Whose they are | Tasks for oneself, for somebody else, for both and for nobody | All but the one for somebody else | `reminders::only_what_is_for_me_or_for_nobody` |
| REM-03 | One that repeats | Leave Sandstone closed for weeks | It is still said at each of its next days, up to 14 of them. One that counts from when it is done is said once | `reminders::one_that_repeats_comes_again_without_opening_the_app` |
| REM-04 | Changing the note | Change the words, tick it, put the note in the Trash | The next one says the new words, then nothing | `reminders::what_is_written_changes_what_comes` |
| REM-05 | Answering one | Press Done, twice, then In an hour, then the notification itself | It is done in the note, once. It comes back after an hour. The note opens at the task | `reminders::answering_one` |
| REM-06 | Turning them off | Tasks, the three dots, choose 07:00, then turn it off, and open Sandstone again | They come at 7, then not at all, and it stays so on this device | `reminders::they_can_be_turned_off_and_come_at_another_hour` |
| REM-07 | The part of an Android phone | Play its file in Belgrade when the clocks change, and in New York | Ten in the morning is ten on the wall there, and nothing is said twice. Needs `KOTLINC` | `reminders::a_phone_says_them_at_the_time_on_the_wall` |
| REM-08 | A name nobody wrote | Answer names that aren't ours | Nothing happens | `reminders::a_name_is_only_what_sandstone_wrote` |

## Dashboards

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| DASH-01 | The menu makes one | Type /dashboard, choose Cold email, press Add to the note | It is in the note with example numbers that say so, one undo takes it out | `dashboards::the_menu_makes_one_and_it_is_kept` |
| DASH-02 | Nothing is asked by itself | Open a note with a dashboard from a web address | Nobody is asked until somebody presses Allow. Only what the dashboard shows stays with the note | `dashboards::nothing_is_asked_until_somebody_allows_it` |
| DASH-03 | Another address | Allow it, change a tile, then change the address | The tile changes nothing, the address asks again. So does a copy in another note | `dashboards::another_address_needs_another_yes` |
| DASH-04 | A key | Allow a service that wants a key, add a wrong one, then the right one, then remove it | It asks for the key, says when it is wrong, shows the numbers, and the key is only in the secure storage | `dashboards::a_key_is_asked_for_and_is_never_in_the_note` |
| DASH-05 | How a key is sent | Bearer, basic, a header, in the address, one of several | It goes where the service wants it | `dashboards::a_key_goes_where_the_service_wants_it` |
| DASH-06 | A service that leads elsewhere | Let a service with a key answer with another address | The key isn’t sent there, and it says where it leads | `dashboards::a_key_doesnt_follow_to_another_place` |
| DASH-07 | When a service fails | Busy, gone, forbidden, wrong, not JSON, still counting | It says what is wrong, the last numbers stay, and it is fine again after | `dashboards::what_goes_wrong_is_said_and_the_last_numbers_stay` |
| DASH-08 | A sheet, and sending | A CSV address, and one that is sent JSON | Rows with names, thousands with commas, and a line that says that it sends | `dashboards::a_sheet_and_something_sent` |
| DASH-09 | Only the internet | Addresses of this computer, the network at home, with a password or a key in them | None of them is asked, and it says why | `dashboards::it_never_asks_this_computer_or_the_network_around_it` |
| DASH-10 | From the notes | A dashboard that reads the table above it, tasks and notes | It shows them, and follows when a cell is changed | `dashboards::it_reads_the_table_the_notes_and_the_tasks` |
| DASH-11 | After closing | Allow, close, open again. Then the same file where nobody allowed it | The last numbers are there at once and nobody is asked again | `dashboards::the_last_numbers_are_there_after_closing` |
| DASH-12 | On another device | Allow it on the Mac with a key, open the note on the phone | The numbers are on both, only the Mac asked, and the key is in nothing that the server has | `dashboards::numbers_go_to_the_phone_and_the_key_stays` |
| DASH-13 | Who may only read | Open a shared note with a dashboard as a reader | It is shown, and can’t be edited or removed | `dashboards::whoever_only_reads_changes_nothing` |
| DASH-14 | Its menu | Show as numbers, Copy, Remove and Undo, Edit | Each does what it says | `dashboards::numbers_instead_of_charts_and_the_rest_of_the_menu` |
| DASH-15 | The keyboard | Arrows onto it and past it, e, Backspace | It is picked, edited and removed | `dashboards::the_keyboard_reaches_it` |
| DASH-16 | As text | Export the note, and paste the Markdown | A code block called dashboard, which becomes one again | `dashboards::it_goes_out_and_comes_back_as_text` |
| DASH-17 | A mistake | A field that isn’t there, a tile that isn’t known, a missing bracket | The tile says it, or the line is named. The other tiles are drawn | `dashboards::a_mistake_is_said_with_its_line_and_only_there` |
| DASH-18 | From an address | New dashboard, From a web address, paste one, Get the data | A first dashboard with the tiles that fit what came. Asked once | `dashboards::an_address_becomes_a_first_dashboard` |
| DASH-19 | Closed too early | Change the lines, press Escape, press Undo, press Ctrl Return | Nothing is lost | `dashboards::closing_it_too_early_loses_nothing` |
| DASH-20 | Writing the lines | Return after a bracket and after a line | The next line starts where it belongs | `dashboards::lines_are_indented_as_they_are_written` |
| DASH-21 | An MCP tool | A dashboard with a tool that only reads | Its numbers are shown after one yes | `dashboards::a_tool_of_an_mcp_service_gives_its_numbers` |
| DASH-22 | A tool that may change things | The same with a tool that doesn’t say that it only reads | It waits for a second yes | `dashboards::a_tool_that_may_change_something_waits_for_a_second_yes` |
| DASH-23 | Choosing a tool | From an MCP service, Look, choose one, add it | The tools are listed with those that only read first, and one press makes a dashboard | `dashboards::a_service_shows_its_tools_and_one_becomes_a_dashboard` |
| DASH-24 | Signing in | Connect, sign in in the browser, come back. Then let the sign-in run out | The numbers come, and later the sign-in is renewed without anybody. Somebody else who knocks gets nothing | `dashboards::somebody_signs_in_in_the_browser_once` |
| DASH-25 | An agent writes one | Read the guide, make a note with a wrong dashboard, then a right one | The wrong one is refused with its line | `dashboards::an_agent_learns_the_language_and_hears_what_is_wrong` |
| DASH-26 | Many in a note | Thirty dashboards in one note | A frame is drawn in time | `dashboards::many_are_fast` |
| DASH-27 | The language | Lines, blocks, values, comments and mistakes | Read as written, and a mistake says where and what | `unit::dash::lang::tests::a_dashboard_is_read_into_lines_blocks_and_values` `unit::dash::lang::tests::a_mistake_says_what_is_wrong_and_where` |
| DASH-28 | Anything somebody writes | Hundreds of broken and endless dashboards | The app never stops or hangs | `unit::dash::lang::tests::nothing_that_is_written_stops_the_app` |
| DASH-29 | The ready ones | Draw all of them at three widths, and put the real services in | None has a mistake, and those with made-up numbers say so | `unit::dash::gallery::tests::every_ready_dashboard_is_right` `unit::dash::gallery::tests::made_up_numbers_give_way_to_real_ones` |
| DASH-30 | The first draft | Numbers, days, kinds, names with spaces, a plain list, nothing | Tiles that fit each, and a good name for the service | `unit::dash::gallery::tests::a_first_dashboard_fits_what_came` `unit::dash::gallery::tests::a_place_is_called_after_its_address` |
| DASH-31 | Copy for AI | Copy the lines with data behind them | The names are in it and no values | `unit::dash::gallery::tests::an_ai_gets_the_names_and_never_the_values` |
| DASH-32 | What a tool answers | Structured data, JSON in text, words | The data is found, and a tool that says nothing may change things | `unit::dash::mcp::tests::data_is_found_in_what_a_tool_says` `unit::dash::mcp::tests::a_tool_that_says_nothing_about_it_may_change_things` |
| DASH-33 | Safe sign-in | The proof from the standard, headers, addresses without https | As the standard has it, and only at safe addresses | `unit::dash::sign::tests::a_proof_is_hashed_as_the_standard_has_it` `unit::dash::sign::tests::addresses_and_headers_are_taken_apart` `unit::dash::sign::tests::it_signs_in_only_at_safe_addresses` |
| DASH-34 | What may be asked | Every kind of address of a computer or a network at home | Only the internet | `unit::dash::web::tests::only_addresses_on_the_internet_are_asked` |
| DASH-35 | What comes back | CSV with quotes, and errors of many services | Rows with names, and the words of the error | `unit::dash::web::tests::a_sheet_becomes_rows_with_names` `unit::dash::web::tests::the_words_of_an_error_are_found` |
| DASH-36 | Charts | Below zero, one value, nothing, a rate that hardly moves | Bars start at zero, only a line may start higher, and each has words for a screen reader | `unit::pieces::chart::tests::a_chart_never_lies_about_size` `unit::pieces::chart::tests::a_chart_is_words_and_a_table_too` |
| DASH-37 | Numbers | Thousands, shares, money, bytes, time, digits, axes | As people write them | `unit::pieces::number::tests::numbers_read_as_people_write_them` `unit::pieces::number::tests::an_axis_has_clean_steps` |
| DASH-38 | A key goes to another device of yours | On the phone Add key, Get it from another device. On the computer Send it, a part of the code, a wrong code, the right one. Then Back in the middle | Only your own devices hear of it. The key is there after the right code and never before. The server neither sees nor keeps it. After Back nothing is asked any more | `dashboards::a_key_goes_to_the_phone_with_a_code` |
| DASH-39 | Keys without an account | Open the window for a key | Nothing about other devices | `dashboards::nothing_about_other_devices_without_an_account` |
| DASH-40 | The lock on a key | Another code, another time, something changed on the way, nonsense, a code as people type it | Only the right code opens it | `unit::dash::hand::tests::only_the_right_code_opens_it` `unit::dash::hand::tests::a_code_is_read_as_people_type_it` |
| DASH-41 | Numbers as large as there are | A line, bars and a small line with the largest and smallest numbers, and with none | They are drawn, and nothing waits | `unit::pieces::chart::tests::numbers_as_large_as_there_are_can_be_drawn` |
| DASH-42 | Something that doubles itself | A dashboard whose words, lists or sums double with every line | It ends with a word on why, in a moment | `unit::dash::run::tests::what_doubles_itself_comes_to_an_end` |
| DASH-43 | Values in words | Lists, true and false, nothing and numbers inside text | As a person would write them, with commas | `unit::dash::run::tests::values_in_words_are_joined_with_commas` |
| DASH-44 | What is allowed is what is asked | Two dashboards that look alike and ask for something else, and two that look different and ask the same | Another yes only for what is really another question | `unit::dash::board::tests::what_is_allowed_is_what_is_asked` |
| DASH-45 | A key of a plugin | A dashboard that names the key of a plugin | It is refused | `unit::dash::board::tests::a_key_of_a_plugin_is_never_that_of_a_dashboard` |
| DASH-46 | A sheet with endless names | A sheet of a thousand columns with long names and 100,000 rows | It is cut, and the memory stays small | `unit::dash::web::tests::a_sheet_with_endless_names_is_cut` |
| DASH-47 | A key that comes back | A service answers with the key it was sent, plain, with percent signs, in base64 or in hex | Dots are in its place | `unit::dash::web::tests::a_key_that_comes_back_is_taken_out` |
| DASH-48 | Numbers from tomorrow | Somebody in a shared note leaves numbers with a time to come | They aren’t shown, and new ones are | `dashboards::numbers_from_tomorrow_are_left_alone` |
| DASH-49 | Where a link leads | Press a link in a list that goes to another service. Not now, then open it, then once more. Press a link to a note | The whole address is shown before the browser opens, once for each service. The note opens | `dashboards::a_link_leads_only_where_somebody_knows` |
| DASH-50 | A sign-in somewhere else | A service sends people to another one to sign in, or says it is another one | It says where that is before the browser opens, or stops | `dashboards::a_sign_in_somewhere_else_is_shown_first` |
| DASH-51 | The same service | Names that belong together, and names that only look like it | Only parts of one name belong together | `unit::leave::tests::only_the_same_service_is_known` |
| DASH-52 | Rows that wrap, and a comparison in a tile half a phone wide | On a narrow phone, look at two tiles with large numbers and a row of five boxes with a width that may wrap | The boxes keep their width and go on in the next line. What the number was before is there whole | `dashboards::in_a_narrow_place_things_go_to_the_next_line_whole` |
| DASH-53 | Cold emails from Smartlead | Make the ready dashboard Cold email, press Use my Smartlead, allow it and paste a key | Sent and replies of today, replied and bounced in 30 days, both charts and the campaigns that sent something. One key for all four questions, and it is not in the note or in an address | `dashboards::cold_emails_come_from_smartlead` |
| DASH-54 | An agent adds a ready dashboard | Give each of the ready ones to notes_create, as it is and with its real place in it, then ones with a function, a name and a tile that don’t exist | Every ready one is added, although nothing was asked for it yet. The others are refused with what is wrong | `dashboards::an_agent_adds_every_ready_dashboard` |

## Plugins

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| PLUG-01 | A plugin runs in its box | Habits is loaded and drawn | Its name and what it wants are read before it runs, and it draws its first page | `plugins::a_plugin_runs_in_its_box` |
| PLUG-02 | A plugin that tries to break out or hang | One that never ends, calls itself forever, points outside its memory, asks without end, or takes all memory | Each is stopped with a reason in words, and Sandstone goes on | `plugins::it_cant_break_out_or_hang` |
| PLUG-03 | A file that is no plugin | Any other file, a damaged one, one that wants the system, one of 9 MB, and a real one with letters changed | Refused with a reason, or it runs. Nothing worse | `plugins::a_file_that_is_no_plugin_is_refused` |
| PLUG-04 | A plugin is ended while it works | It is removed or changed in the middle | It stops at once | `plugins::it_ends_when_it_is_told_to` |
| PLUG-05 | Add one of ours, use it, open Sandstone again | Apps, Habits, Add, New habit, a name, Return, a tick. Search for its command. Close and open | It says what it may do first. It is in the sidebar, the field is empty for the next one, and the tick is there tomorrow | `plugins::one_of_ours_is_added_used_and_still_there_tomorrow` |
| PLUG-06 | Add one from a file that nobody checked | Choose the file, look at the window, turn on notes without a folder, turn it off, Add anyway | A warning that we haven’t looked at it. Nothing is on by itself. Notes without a folder are asked about. It then can do nothing, and its page says so | `plugins::one_that_nobody_checked_can_do_nothing_until_it_is_allowed` |
| PLUG-07 | A plugin that says it is ours | The id of ours in another file, a new id that ends like ours, Sandstone as its maker, and a file put straight into the database | Refused. For our id our own file runs | `plugins::nobody_can_say_that_they_are_us` |
| PLUG-08 | A plugin that may read one folder | It asks for all notes, one from another folder by its number, folders, tasks, a search, and to change something. Then the permission is taken back | Only that folder, and the rest is as if it weren’t there. Nothing is changed. Then nothing at all | `plugins::it_reads_only_the_folders_somebody_chose` |
| PLUG-09 | A plugin that may change one folder | A new note, more words, a move to another folder, a change in another folder, the Trash | Only in its folder. Removed is in the Trash. It is all under its name on the page of what agents did | `plugins::what_it_changes_can_be_undone_and_is_only_where_it_may_be` |
| PLUG-10 | What a plugin keeps | Two plugins keep things, one of them without end | Neither sees the other’s. 60 KB for a thing and 2 MB for all, with a reason | `plugins::each_keeps_its_own_things_and_not_without_end` |
| PLUG-11 | A plugin asks the internet | Its own service, others, addresses that look alike, computers at home, http, files. A service that wants a key | Only the services it named, only https. The key is asked for after a press, and the plugin never sees it | `plugins::it_asks_only_the_services_it_named` |
| PLUG-12 | A block of a plugin in a note | /habits and Return, its menu, copy as Markdown and back, remove, undo | It is drawn in the note, stays a code fence in files, and comes back | `plugins::a_block_goes_in_a_note_and_out_as_text` |
| PLUG-13 | A block of a plugin that isn’t here | A note from somebody else with one of ours and one that nobody knows | It says so, offers ours, and the note stays open. What the unknown one keeps is untouched | `plugins::a_block_of_a_plugin_that_isnt_here_says_so` |
| PLUG-14 | A board in somebody else’s plugin | A card to another column, then New | A line shows where it goes, it lies there at once, and both notes are in that column | `plugins::a_card_is_dragged_and_added` |
| PLUG-15 | A plugin breaks | One that stops as soon as it is asked something, beside Habits | Its page says that it stopped, with Start it again. The other one goes on | `plugins::a_plugin_that_breaks_stops_alone` |
| PLUG-16 | Remove a plugin and undo, delete what it saved and undo | From its menu and its window | It is back with everything, both times | `plugins::removing_one_can_be_undone_and_what_it_saved_stays` |
| PLUG-17 | Reminders of a plugin | Start Focus, turn reminders off and on, times that aren’t times | There is one, it is gone at once, and wrong times are refused | `plugins::reminders_come_from_those_that_may` |
| PLUG-18 | A field that a plugin listens to | An amount in Exchange rates, one letter more | It is worked out again after each letter | `plugins::every_letter_is_heard_where_it_matters` |
| PLUG-19 | The list of plugins that others made | A list we signed, changed on the way, signed by somebody else, an older one, one that takes a plugin off | Only ours counts, and only a later one. It is fetched only when somebody looks for plugins. The bad one is stopped, with why | `plugins::the_list_is_ours_and_what_turns_out_bad_is_stopped` |
| PLUG-20 | What a plugin keeps, on two devices and a stranger’s | The same thing made on both before signing in, more while the page is open, one removed | Both have the same, the later one stays, the open page changes by itself. The stranger has none of it | `plugins::what_it_keeps_is_on_every_device_and_nobody_elses` |
| PLUG-21 | Begin a plugin in a terminal | sandstone plugin new, check, a name that is taken, a wrong name, a wrong file | A folder with everything in it, or a reason. Nothing is written over | `plugins::a_plugin_is_begun_and_looked_at_in_a_terminal` |
| PLUG-22 | Work on a plugin while Sandstone is open | Build it again, half a file, one that wants more than before | The new one is there by itself. Half a file is waited for. More is asked about | `plugins::it_is_added_again_when_its_file_changes` |
| PLUG-23 | The guide for making plugins | Every icon and the example in it | All of it is there | `plugins::everything_the_guide_shows_is_there` |
| PLUG-24 | A board of 500 cards in a plugin | It is drawn again | Under 0.4 seconds, beside the window and not in its way | `plugins::a_board_of_many_cards_is_drawn_soon` |
| PLUG-25 | What a plugin says about itself | Right ones, and mistakes in each field | Read, or a reason that names the field | `unit::plug::about::tests::what_it_says_is_read_and_mistakes_are_named` |
| PLUG-26 | Services a plugin can name | Names on the internet, numbers, computers at home, addresses with more in them | Only names on the internet | `unit::plug::about::tests::it_can_only_ask_for_names_on_the_internet` |
| PLUG-27 | A new version wants more | Less, the same, one more service, every note | More is noticed | `unit::plug::about::tests::wanting_more_is_noticed` |
| PLUG-28 | A name with hidden signs | Signs that turn words around, new lines | They are left out | `unit::plug::about::tests::a_name_is_what_it_looks_like` |
| PLUG-29 | What a plugin draws | Everything it can write | Drawn as it was written | `unit::pieces::read::tests::a_drawing_is_read_as_it_was_written` |
| PLUG-30 | A drawing that makes no sense | Wrong kinds, huge numbers, 50 deep, 9,000 pieces | Something that can be drawn, and a word that there is more | `unit::pieces::read::tests::whatever_somebody_writes_can_be_drawn` |
| PLUG-31 | What can be pressed in a plugin, read aloud | An icon without words | It has a name | `unit::pieces::read::tests::what_can_be_pressed_has_a_name` |
| PLUG-32 | No list yet | Open Apps when our site has no list of plugins | Nothing is said about it | `plugins::before_there_is_a_list_nobody_hears_of_it` |
| PLUG-33 | The kit | The tests of the kit and of every example in it | They pass | `plugins::the_kit_and_the_examples_pass_their_own` |
| PLUG-34 | Ours are built from their source | Change the kit or an example without building | The run fails until `kit/build` was run | `plugins::what_is_built_in_is_what_the_source_says` |
| PLUG-35 | Many small drawings | Hundreds of small tables and charts in one drawing | No more than one can draw, and a word that there is more | `unit::pieces::read::tests::many_small_tables_and_charts_are_not_more_than_one_can_draw` |
| PLUG-36 | A name that looks like ours | Sandstone with letters of other alphabets, digits, accents or gaps | It is refused, and real names aren’t | `unit::plug::about::tests::letters_that_look_like_ours_are_seen` |
| PLUG-37 | A key and a plugin | A service that writes the key back, in answers and in errors. A plugin that wants the key sent in another way | The plugin never gets the key, and the key is only sent as it was allowed | `plugins::a_key_never_comes_back_to_the_plugin` |
| PLUG-38 | A link in a plugin | Press a link to a service it may ask, and one to another | The first opens. The second shows the whole address first | `plugins::a_link_of_a_plugin_shows_where_it_leads` |
| PLUG-39 | A plugin draws in its own place | Text with a place far above, huge text pushed up | Nothing is over the line that says who made it | `plugins::a_plugin_draws_only_in_its_own_place` |
| PLUG-40 | The caret | A plugin that wants the caret when it opens | It gets it only after somebody pressed something in it | `plugins::a_plugin_takes_the_caret_only_after_a_press` |
| PLUG-41 | What a plugin hears of | Change a note in a folder it may read, and one in another | It hears only of the first | `plugins::a_plugin_hears_only_of_notes_it_may_read` |
| PLUG-42 | Saving without end | A plugin saves the same large thing 2,000 times at once | It is stopped at about 16 MB | `plugins::it_cant_save_without_end_in_one_go` |
| PLUG-43 | Only what changed is drawn | Move one card on a board plugin with 100 and with 500 | Only that card and its columns travel, and the result is what the whole drawing would be | `plugins::a_card_moves_without_drawing_the_others_again` |
| PLUG-44 | Only what changed is read | Ask for the same list of notes twice, with one changed, one moved and one new | The second answer has the changed and the new one, and says where the others were | `plugins::a_list_only_says_what_is_new` |
| PLUG-45 | A plugin that says “the same” wrongly | Something never drawn, the same thing twice, one inside itself again and again | It draws everything once more, and a drawing never grows out of itself | `unit::pieces::read::tests::what_is_the_same_is_taken_from_the_last_drawing` `unit::pieces::read::tests::a_drawing_cant_grow_out_of_itself` |
| PLUG-46 | A canvas in somebody else’s plugin, by hand | Two cards, write on one, move one, pull an arrow, pull its corner, an arrow key, Delete, Undo, draw a line | Each is there at once and doesn't jump, it is on the canvas, the arrow goes and comes back with its card, and the list of what was done has a few lines and not one for each | `plugins::a_canvas_made_with_the_kit_works_by_hand` |
| PLUG-48 | A plugin on the same canvas as everybody | Open a canvas in somebody else’s plugin, let an agent draw on it, let the plugin draw, look at it in Canvas, take the plugin's step back in the list of what was done | Each sees what the others drew at once, and the step is taken back whole | `plugins::a_plugin_draws_on_the_same_canvas_as_everybody` |
| PLUG-49 | Which canvases a plugin may see | Refuse canvases, choose only a folder, allow only looking, then drawing; send an arrow to nothing, a line with one point, a note that isn't there | It sees only canvases of the workspaces chosen, draws only when that is allowed, never learns the name of a note it may not read, and nothing senseless is drawn | `plugins::a_plugin_only_sees_the_canvases_somebody_chose` |
| PLUG-50 | Two people on a canvas | Ana and Bo open the same canvas, Ana points, drags a card, lets go, moves twice quickly, Bo follows Ana, then each follows the other, Ana comments on a card, Bo leaves | Each sees the other's pointer where it is, the card glides along on the other screen and doesn't jump when it is let go, the page of who follows goes along and doesn't drift, the comment is on the card for both, and who left is gone at once | `people::two_work_together_on_a_canvas` |
| PLUG-51 | A board with a plugin’s own cards | Drag one above another in the next column, move one with the keys | It lies there at once and stays. Without a New from the plugin there is none | `plugins::cards_of_its_own_move_on_a_board_too` |
| PLUG-52 | A board of a plugin that may read one folder | Ask for all, for another folder, change something, and draw a note by its number | Only cards of its folder. A note that it may not read isn’t drawn | `plugins::a_board_shows_only_what_a_plugin_may_read` |
| PLUG-53 | A plugin that changes columns | By itself, after a press, in another folder, with none, with strange ids and names | Only after a press and in its folder, and the names and ids are clean | `plugins::a_plugin_changes_columns_only_after_a_press` |
| PLUG-54 | Tasks for a plugin that may read one folder | Ask for tasks, and draw a task and the name of a note from elsewhere by their numbers | Only those of its folder, and nothing else is drawn | `plugins::tasks_are_only_those_a_plugin_may_read` |
| PLUG-55 | A plugin that adds a task | By itself, after a press, with a day in its words, and where it may only use another folder | Only after a press and where it may. It is there at once, with its day | `plugins::a_plugin_adds_tasks_only_after_a_press` |
| PLUG-56 | A long list of a plugin | 900 lines on its page, scrolled to the end, and 230 in a note | Only what shows is made, and the last one can be reached. In a note it has the first 200 and says how many more there are | `plugins::a_long_list_is_drawn_as_far_as_it_shows` |
| PLUG-57 | A month of a plugin that may read one folder | Ask what has a day, for the folders and for what is on in other calendars, before and after that is allowed. Draw a note from elsewhere and an event by their numbers | Only what is in its folder. Other calendars are allowed by themselves, their link is never told, and nothing else is drawn | `plugins::a_month_has_only_what_a_plugin_may_read` |
| PLUG-58 | A plugin’s own things on a month | Drag one to another day, press a day, and put the month in a note | It lies there at once and what is beside it stays. The press goes to the plugin and makes no note | `plugins::what_a_plugin_puts_on_a_day_is_pressed_and_dragged` |
| PLUG-59 | Notes as rows, of a plugin that may read one folder | Draw all notes, a folder that isn’t allowed, and notes by their ids with one from elsewhere. Once may it change them, and once only read | Only what is in its folder, in the order it said. There is a New note only where it may change them | `plugins::rows_have_only_what_a_plugin_may_read` |
| PLUG-60 | Notes as rows in a note | A plugin with a block that shows 230 notes. Press a status in it | The first 200, and it says how many more there are. The status changes, and the list beside the note isn’t mixed up with it | `plugins::rows_in_a_note_are_the_first_of_them` |
| PLUG-61 | People are allowed by themselves | A plugin that may read every note but not people, then people but not notes, then both | Without people it never hears of a note with a card. With people alone it hears names and cards, and no other note | `plugins::people_are_allowed_by_themselves` |
| PLUG-62 | What a plugin does to people | It changes a phone and adds somebody. Turn each back, one of them after changing the same card by hand. Ask for an empty page by itself, and after a press | It is said and listed. Turning back brings the card as it was, without what somebody wrote since. Only a press opens an empty page | `plugins::what_a_plugin_does_to_people_is_undone` |
| PLUG-63 | The window asks for people | Add a plugin that wants people, choose one folder, then a whole space | It says See your people, or See and change your people, and what that is. One folder isn’t enough, and it says so | `plugins::the_window_asks_for_people_in_whole_spaces` |
| CV-31 | Three on one canvas, one far away | Ana, Bo and Cy, whose line takes 300 ms each way. Each moves a card at once, then all three the same card, then Ana removes what Cy is moving | Each sees the two others, no card goes back on anybody's screen, and in the end all have the same canvas, with no arrow that leads nowhere | `people::three_on_one_canvas_with_one_far_away` |
| CV-32 | Somebody who may only look | Their app says that they draw a line and move a card on a shared canvas | Others see where they point, and nothing moves or is drawn | `unit::beside::tests::who_only_looks_at_a_canvas_moves_nothing_on_it` |

## Agents

| Code | What | Do | Expected | Checked by |
|---|---|---|---|---|
| AG-01 | A real agent | `sandstone mcp` beside an open window: look, be let in, change a note, press Allow. Close the window and call again | It sees nothing before somebody chooses. The change waits for the yes. The last call opens Sandstone | `window::an_agent` |
| AG-02 | Nothing before a choice | An agent that was never here calls | Told that it may not see anything. The message opens the page, and Read lets it read | `agents::nothing_is_seen_until_somebody_chooses` |
| AG-03 | Off | A folder is off, ask for everything in it by name, id, word, date, task and canvas | As if it isn't there, in the same words. The person sees the try in the list | `agents::what_is_off_is_answered_as_if_it_is_not_there` |
| AG-04 | Read | Every action that changes | Refused and listed, nothing is changed and no card shows | `agents::read_reads_and_changes_nothing` |
| AG-05 | Ask me | A change, then Don't allow, then again and Allow | Waits until then. A press in the first half second does nothing | `agents::it_asks_and_waits_for_a_yes` |
| AG-06 | Don't ask again | Tick it for tags in one folder | Not asked there for tags. Asked in other folders, for other changes, and after X on the page | `agents::it_stops_asking_where_somebody_said_so` |
| AG-07 | The note changed while the card waited | Move the note, then Allow | Asked again with the new place | `agents::a_change_that_is_different_by_then_is_asked_again` |
| AG-08 | Choose while a card waits | Change, Read or Off for that folder | The card is answered by that | `agents::a_new_choice_answers_the_card` |
| AG-09 | Undo what an agent did | Every action that changes, undo, undo again | All as before to the letter, then all as after | `agents::every_change_can_be_undone_and_done_again` `agents::there_is_a_test_for_every_action` |
| AG-10 | Undo after somebody wrote there | Two changes to a line, undo the first | The newer words stay, and the message says so | `agents::what_somebody_wrote_since_is_not_undone` `unit::agents::write::tests::a_change_somebody_made_since_is_not_undone` |
| AG-11 | Both write in one note | Type, the agent adds a part, go on typing, undo the agent's | The caret stays and what the person wrote stays | `agents::it_writes_in_the_note_that_is_open_and_the_caret_stays` |
| AG-12 | Pause and disconnect | The switch, then Disconnect, then Undo | Refused with the reason, and let in again | `agents::paused_and_disconnected_agents_get_nothing` |
| AG-13 | Wrong calls | Words that aren't there or are there twice, unknown fields, links to nowhere, no such column or date | Says what is wrong. Nothing is changed | `agents::writing_needs_the_exact_words` `unit::agents::acts::tests::a_date_is_read_in_the_ways_agents_write_it` |
| AG-14 | Rewrite a whole note | Read it, write it back, then with one word changed | No change, then one block. Links and marks stay, and the old words are a version | `agents::a_whole_note_keeps_what_stays` `unit::agents::write::tests::what_is_left_alone_stays_the_same_block` `unit::agents::write::tests::steps_lead_there_and_back` |
| AG-15 | Columns | Remove one with cards in it, move a card above another | The cards are in the column beside it. The order is as asked | `agents::no_card_is_lost_with_its_column` |
| AG-16 | An app that was removed | Call one of its actions | Told that it isn't added | `agents::actions_go_with_their_app` |
| AG-17 | The list after a restart | Two changes, start again, undo the last | Both are listed and it is undone | `agents::it_is_all_there_the_next_time` |
| AG-18 | The protocol | An agent of 2024, 2025 and 2026, and wrong messages | Each gets its version, and the right code for what is wrong | `agents::wire::an_agent_of_today_and_one_of_tomorrow_are_both_understood` |
| AG-19 | Stop a call | Stop one that waits, hang up on another, ask for something else meanwhile | The card goes and nothing is changed. Others are answered at once | `agents::wire::a_call_that_waits_can_be_stopped_and_holds_up_no_other` |
| AG-20 | Sandstone isn't open | Call without it | Told to ask the person to open it | `agents::wire::it_says_when_the_app_is_not_open` |
| AG-21 | Connect | Add it for me, Disconnect, Undo, and a file that is broken | One entry goes in and out. The rest of the file stays letter for letter, and a broken one isn't touched | `agents::connecting_adds_an_entry_and_disconnecting_takes_it_out` `unit::agents::setup::tests::an_entry_goes_in_and_everything_else_stays` `unit::agents::setup::tests::a_file_that_is_something_else_is_left_alone` `unit::agents::setup::tests::a_table_goes_in_and_out_of_toml` |
| AG-22 | Levels on the page | A space, a folder of its own, X, Undo | Each choice counts at once and can be undone | `agents::levels_are_chosen_on_the_page` |
| AG-23 | The list of actions | Every one | Says what it takes. None shares, publishes, pays or deletes for good | `unit::agents::acts::tests::every_action_says_what_it_takes` |
| AG-24 | An agent gives notes to people | By name, by email address and “me”, somebody who isn’t there, and without an account | It gives them to those who can open them, and says who there is when a name is wrong | `agents::an_agent_gives_notes_to_people_who_can_open_them` |
| AG-25 | An answer too long for an agent | Read a note of 12,000 lines, and list notes | It comes in parts that say where to go on. No line is missing or there twice | `agents::a_long_answer_comes_in_parts` |
| AG-26 | Tasks with a day from an agent | It adds "Clean the glass @Vesna every day", reads, ticks, and changes the words of the note | Who, when and how often are understood and said. Ticked, it goes to its next day, and changed words keep who it is for | `agents::it_plans_tasks_as_people_do` |
| AG-27 | A folder that is off isn’t there either | Name it by its number, and name another one that is twice there | The same words as for a folder that doesn’t exist. What is off isn’t in any path | `agents::a_folder_that_is_off_is_not_there_either` |

## Agents that are somewhere else

A real client without a window, a real server and the app of the person beside them. The server's own scenarios for this
are KEY and RUN in its list.

| Code | What | Steps | What must happen | Played by |
| --- | --- | --- | --- | --- |
| FAR-01 | An agent on a server | Make a key, choose nothing, then Read for a folder, then Change. Read, write, make a note, and undo it on a device that was off | It sees nothing before that, then only the folder. What it hears as done is on the server. The list and the undo work on every device | `elsewhere::an_agent_on_a_server_reads_and_writes` |
| FAR-02 | No connection | Take it away, read, write, kill the client, start it, bring the connection back | It reads what it has and is told since when. Its change is kept there, survives, and arrives once | `elsewhere::a_machine_without_a_connection_keeps_what_an_agent_did` |
| FAR-03 | Never a connection | Start it while the server is off, then turn that on | Says that the server can’t be reached from this machine, and goes on by itself | `elsewhere::a_machine_that_never_had_a_connection_says_so` |
| FAR-04 | All at once | The person and two machines with the same key write in one note, six times | Every line is there. What it has not seen it can’t write over | `elsewhere::a_person_and_two_machines_write_in_one_note` |
| FAR-05 | Many calls at the start | Six calls while no client runs | One client starts, and all six are answered | `elsewhere::many_agents_on_one_machine_start_one_client` |
| FAR-06 | Asking | Allow on one of two devices, then don’t. Cut the connection, stop the agent and choose Change while a card is there | The card is on both and goes from both. It comes back after the connection. A stopped agent takes it away, and a choice answers it | `elsewhere::an_agent_asks_its_person_wherever_they_are` |
| FAR-07 | A key taken back | Disconnect in the middle of a call | The call ends, the client ends and the notes on that machine are deleted | `elsewhere::a_key_that_was_taken_back_is_over_at_once` |
| FAR-08 | An old client | The server asks for a newer one | It is told how to update. Its copy stays | `elsewhere::an_old_client_says_how_to_update_it` |
| FAR-09 | The server is put back | Back up, let it make a note, put the backup back | Notes from before and after are there, on new devices too, and it goes on | `elsewhere::a_client_goes_on_after_the_server_was_put_back` |
| FAR-10 | Calls without end | 64 calls at once | It is told to wait after 60 in a minute | `elsewhere::an_agent_that_calls_without_end_is_slowed_down` |
| FAR-11 | Pause | Turn agents off on one device and on again on the other | Both show it, and it is told who paused it | `elsewhere::all_agents_stop_at_one_press` |
| FAR-12 | The protocol with a key | Start `sandstone mcp` with it, list, read, and give a note to “me” | It answers as in the app. “Me” is the person, given by the agent | `elsewhere::an_agent_speaks_the_protocol_with_a_key` |
| FAR-13 | The agent of a guest | A guest lets one change everything, may read, then edit, then is removed | It never does more than its guest, and sees nothing after that | `elsewhere::an_agent_goes_no_further_than_its_guest` |
| FAR-14 | The page | Make a key without a name and with one, copy it, make a new one, disconnect | The key is shown once. The old one stops at once. The page says when and from where it was used | `elsewhere::a_key_is_made_and_taken_back_on_the_page` |
| FAR-15 | An agent on the web, with everything real | Sign in as claude.ai does, read, ask for a change and allow it, kill its copy, read again, disconnect | It is answered at once, and by a stream while it waits. Its copy takes little memory, starts again by itself, and is deleted at the end | `elsewhere::an_agent_on_the_web_reads_and_writes` |

## Syncing and people

These start the real server from `../server`, which needs Go. Without it they say so and are skipped.

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| SY-01 | Notes from before signing in | Sign in with notes, folders, tags and pictures there already, then on an empty device | Everything is on both, once | `syncing::notes_from_before_come_to_a_new_device` |
| SY-02 | Two write in one note | Open it on two devices and write in different lines, and in the same one | Both have all words within a moment, and the caret stays where it was | `syncing::two_write_in_the_same_note` |
| SY-03 | Without a connection | Write, move and remove on both while the server is away, then bring it back | Everything of both is there. Nothing is asked | `syncing::what_was_written_without_a_connection_comes_together` |
| SY-04 | A shared space | Invite somebody, both write in it, then one is taken out | Only what is in that space is shared, and it goes from the device of who left. Their own notes stay | `syncing::a_shared_space_and_leaving_it` |
| SY-05 | Pictures | Put pictures in a note on one device | They are shown on the other. A picture in two notes is sent once | `syncing::pictures_come_too` |
| SY-06 | Remove and undo | Remove a note, a folder and a space, and take each back | The other device follows both times, with everything that was in them | `syncing::removing_and_undo_reach_everybody` |
| SY-07 | A canvas for two | Move a thing on one device and write on it on the other | Both changes are there | `syncing::a_canvas_comes_together` |
| SY-08 | Without Plus | Write while nothing is paid, then pay | Everything stays on the device and says that it waits. Then it goes | `syncing::without_plus_changes_wait` |
| SY-09 | Sign out and in again | Sign out, change things on both, sign in again | No words are lost, and nothing is there twice | `syncing::signing_out_and_in_again_loses_nothing` |
| SY-10 | Signed out from elsewhere | Sign a device out on another one | It says so, and its notes stay on it | `syncing::a_device_signed_out_elsewhere_keeps_its_notes` |
| SY-11 | Somebody who may only read | Share one folder to read, and change something in it anyway | They see that folder and nothing else. The change goes back to how it was | `syncing::a_guest_who_may_only_read` |
| SY-12 | Anything at once | Three devices write, move, remove, take back and lose their connection at random. `SEEDS=300` for a long run | All of them end up with exactly the same, and the screen shows what is on the disk after each step | `syncing::anything_at_once_ends_the_same` |
| SY-13 | The same line | Two write in one line at the same time | The words of both are whole | `merging::both_write_in_the_same_line` |
| SY-14 | Bold and words | One makes words bold while another writes among them | The words are there, and bold where they should be | `merging::bold_from_one_and_words_from_the_other` |
| SY-15 | A line that went | One removes a line that another ticks | It goes, and nothing else does | `merging::a_line_gone_on_one_and_ticked_on_the_other` |
| SY-16 | Details of both | One sets a date, another a tag and a stage | All of it is there | `merging::details_and_tags_of_both` |
| SY-17 | A thing on a canvas | One moves it, another writes on it | It is moved and has the words | `merging::a_thing_moved_by_one_and_written_on_by_the_other` |
| SY-18 | Any changes merge | Random changes on three copies, put together in any order | Always the same note | `merging::any_changes_on_three_devices_end_the_same` |
| SY-19 | The caret | Words of others arrive before and after it, also in a selection | It stays between the same letters | `merging::open::the_caret_stays_between_the_same_letters` |
| SY-20 | Undo is mine | Write, let others write, undo and redo | Only my own words go and come back | `merging::open::undo_takes_back_only_what_was_done_here` |
| SY-21 | Undo of a shared line | Undo a new line that somebody else wrote in meanwhile | Their words stay | `merging::open::undo_of_a_line_that_somebody_else_wrote_in_keeps_their_words` |
| SY-22 | The same place | Two write at the same place at once | One after the other, never letter by letter | `merging::open::two_who_write_at_the_same_place_are_not_mixed` |
| SY-23 | Arriving at any moment | Changes arrive between typing, undo, pasting and dragging | The note is always whole | `merging::open::anything_that_arrives_between_anything_that_is_done` |
| SY-24 | Something moves to another space in the moment this device is told of the old one | Hear of the new place, and then what was read before that | It stays in the new place. This happened about once in 80 long random runs, and then one device showed a note in the wrong space for good | `syncing::old_news_of_another_space_does_not_move_a_note_back` |
| SY-25 | Remove a folder and undo it, while somebody else puts something in it | Undo before the server heard of it | What was put in it is in it here too. Found in one of 400 long random runs | `syncing::what_came_for_a_folder_that_was_gone_for_a_moment` |
| SY-26 | The server loses its database and a backup from before takes its place | Notes, folders, spaces and pictures from after it are on three devices | All of it comes back by itself, also for a device that never saw it | `going_back::what_was_done_since_the_backup_comes_back` |
| SY-27 | A device that was away comes back after that | Others went on meanwhile | What they did stays, what it did counts too, and what was removed long ago stays removed | `going_back::a_device_that_comes_late_changes_nothing_back` |
| SY-28 | Shared spaces after that | One was shared after the backup | Words of both are there, the owner’s space is made again, nobody has copies of what isn’t theirs, and the invitation has to be sent again | `going_back::spaces_of_others_after_going_back` |
| SY-29 | The server is newer than this app and can’t talk with it | Signed in | It says “Update to sync”, keeps all that is written, signs nobody out, and syncs once it is updated | `syncing::an_app_that_is_too_old_is_told_to_be_updated` |
| SY-30 | A picture is sent before its note is on the server | After a backup was put back, another device puts the note there first | It is sent again as soon as the note is there, and within seconds in any case. Once others were without it for ten minutes | `unit::sync::line::tests::a_file_that_came_before_its_note_is_sent_again_soon` `going_back::what_was_done_since_the_backup_comes_back` |
| SY-31 | One task planned on two devices | Without a connection, move its day on one and give it to somebody on the other. Tick one that repeats on both | Both changes stay. The tick counts once | `merging::a_task_planned_on_both` `unit::plan::tests::two_ticks_without_a_connection_count_once` |
| SY-32 | Move a folder while its notes are being sent, and the connection goes | The server took a note, the answer was lost, the folder is in another space now | It stays where it went, and the server hears that | `syncing::what_moved_while_it_was_on_its_way_stays_where_it_went` |
| SY-33 | Two names for a space at the same time | Rename a space on one device. Before it hears that the name was taken, give it the old name, or a third one, on the other | Both have the last name | `syncing::two_names_for_a_space_at_the_same_time_are_one_in_the_end` |
| SY-34 | Something new while the last thing is being shown | A space gets another name just as the window is given the one before | Both arrive, and the last one stays | `syncing::a_name_that_comes_while_the_one_before_is_being_shown_is_not_lost` |

## Account and sharing

With the real server, as Syncing. A stand-in says who has paid.

| Code | What | Do | Expect | Checked by |
| --- | --- | --- | --- | --- |
| SH-01 | Sign in by typing | Type an address that isn’t whole, then a whole one. Type a wrong code, then the right one over it, then a name | It says what is wrong each time, goes on at the sixth digit, and shows the account | `people::signing_in_by_typing_and_paying` |
| SH-02 | Get Plus | Press Continue for free right after signing in. Then go to pay and come back without paying, then pay. Also pay without pressing anything after, from the small window at the foot of the sidebar. Then let Plus end | The window closes and nothing was bought. It says that nothing has arrived, then that there is Plus, and the notes sync at once. The small window says that the notes are saved, what Plus has, and later that it ended | `people::signing_in_by_typing_and_paying` |
| SH-03 | Devices | Sign another device out from the list, change the name, sign out here | The other one says so. The notes stay on both | `people::devices_and_signing_out` |
| SH-04 | Delete the account | Type another address, then the right one with a subscription that goes on, then with one that ends | Only the last one deletes it. Nothing is left on the server, and the notes stay here | `people::deleting_the_account` |
| SH-05 | The foot | Lose the connection for a moment, then for longer, then have it back | A moment isn’t mentioned. Then it says Offline, and Synced when it is over | `people::what_the_foot_says` |
| SH-06 | Into a space | Invite somebody, take it back, invite again. They join, become the owner and take the first one out | Both see each step at once, and the one who joined is shown the space | `people::inviting_into_a_space_and_out_again` |
| SH-07 | Leave a space | Join a space of somebody else and leave it from the menu of spaces | It goes from this device. Only its owner can rename it | `people::leaving_a_space` |
| SH-08 | One note | Share one note to read, let them write, then take it back. Say no to another invitation | They have only that note, under From and the name of who shared it, and it goes when it is taken back | `people::sharing_one_note` |
| SH-09 | Without Plus | Press Share without an account, without Plus, and where there is no server | It says what is missing, with the button for it. Without a server there is nothing about any of this | `people::sharing_without_an_account_or_plus` |
| SH-10 | Only to read | As a guest who may read or comment, type, paste, tick, move, tag, pin and remove, also the folder | Nothing changes and it says why. Copying, moving around and own notes work as always | `people::nothing_changes_for_who_may_only_read` |
| SH-11 | A guest who may edit | Pin the note, add one in the same folder, then remove the folder and move the note beside it | The first two work. The folder stays where its owner has it | `people::a_guest_who_may_edit_does` |
| SH-12 | Each other in a note | Two open the same note. One writes, then the other in the same line, then one selects words. Wait. Go to another note and back | Faces in the bar, and a caret in the right place on both sides at every moment. The name over it goes after a few seconds. Who leaves is gone at once | `people::two_see_each_other_in_a_note` |
| SH-13 | A reader in a note | Somebody who may only read opens the note and presses in it. Press their face | They have a face and no caret, and it says that they are reading | `people::who_only_reads_has_a_face_and_no_caret` |
| SH-14 | Each other on a canvas | Two open the same canvas and one selects a card, then lets it go | The other sees an edge and a name around it, only as long as it is selected | `people::two_see_each_other_on_a_canvas` |
| SH-15 | A public note | Turn on Anyone with the link can read, then Search engines may show it. Write in the note. Turn it off on another device and write on | The link opens the note in a browser within seconds of each change. Once it is off the link is dead for good, and writing doesn’t bring it back | `public::from_a_note_to_a_page_and_back` |
| SH-16 | What goes on the page | Every kind of block, words that look different, a link to another note | All of it is there with its look. A link to a note that isn’t public is only words | `public::everything_a_note_can_hold` |
| SH-17 | A picture on the page | Make a note with a picture public | The picture can be seen, and nothing else of the note’s files is told | `public::a_page_with_a_picture` |
| SH-19 | Your own other device in a note | Open the same note on two devices of one person and write on one | Each shows the caret of the other with the name of that device, and it goes with the words. It is gone when the note is left | `people::ones_own_other_device_is_there_too` |
| SH-20 | The six boxes of the code | Type letters between the digits, paste the whole line of the email, and paste behind digits that are there | Each digit has a box, only digits go in, and what was pasted counts | `people::the_six_boxes_of_the_code` |
| SH-18 | A page that is behind | Change a public note and close the app at once, with the server gone for a moment | The page is made up to date the next time | `public::a_page_that_was_behind_when_the_app_closed` |

## Comments

| Code | What | Do | Expect | Checked by |
| --- | --- | --- | --- | --- |
| CM-01 | From first to last | Select words and comment on them, answer, change the answer, delete it and undo, resolve and undo. Press the words, press Esc. Open the list, resolve, and open it again from there | Each step is on the screen at once. Words with an open thread have a green line. A resolved one is under Resolved and can be opened again | `remarks::a_thread_from_first_to_last` |
| CM-02 | After closing | Comment, close the app, open it. Then delete the note for good | The comment is there, and goes with the note | `remarks::comments_are_there_after_closing` |
| CM-03 | Words that change | Comment on words, then write before them and in them, split the line, and delete all of it. Undo | The line stays under the right words, also when the same ones are nearby. When they are gone, the thread says so and can still be read | `remarks::a_comment_follows_its_words` |
| CM-04 | Half an answer | Write half an answer and press somewhere else. Empty it and press again. Comment with nothing selected | Half an answer stays open, an empty one closes. Without words it says to select some | `remarks::what_is_written_is_not_lost_by_a_press_beside_it` |
| CM-05 | On a canvas | Select a card and comment on it, close, open from the mark on the card, resolve. Go to another canvas | The thread is beside the card. The mark goes when it is resolved | `remarks::on_something_on_a_canvas` `remarks::the_way_to_a_comment_comes_once_and_stays_where_it_is` |
| CM-06 | Between people | Comment without an account, sign in, let somebody comment. They answer, comment and resolve. Delete theirs | Everybody has the same threads. Somebody else’s words can’t be changed, and only who may edit can delete them | `remarks::between_people` |

## News

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| NEW-01 | Somebody else writes in a note | Have it closed, on two devices. Let them write, open it on one. Let them write while it is open, and while the window is behind another program | A dot in the list on both devices, and a line beside what is new when it is opened. Then the dot is gone on both. What is written while you look gets no line. What came before you had the notes, and what you wrote yourself, is never new | `news::what_somebody_wrote_is_marked_until_it_is_seen_on_one_device` |
| NEW-02 | Look at it offline | Open the note without a connection, then connect | The other device hears of it then | `news::seen_without_a_connection_is_told_later` |
| NEW-03 | The bell | Nothing new. Then a comment and a note for you. Press the bell, press the comment. Later Mark all as seen | The bell has a dot until the list was open on one device. The comment opens its thread. All dots go at once | `news::the_list_of_news` |
| NEW-04 | A task you gave is done | Give somebody a task and leave another for nobody. Let them tick both, press the bell, press the line | The bell only tells of the one you gave, with who did it and in which note. A press goes to it. Who ticked it isn’t told | `news::a_task_that_is_done_is_told_to_who_gave_it` |

## A new device

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| ARR-01 | Sign in on a new device | Open Sandstone where nothing was written yet. Sign in from the first page, once with no notes anywhere, once offline | The first page offers to sign in. Then it says that the notes are on their way, that there are none, or that you are offline. The notes come by themselves | `arriving::signing_in_on_a_new_device` |
| ARR-02 | A picture that isn't here yet | Open a note whose picture has not come | In its place it says that the picture is on its way, comes when you are online, or isn't on this device. It is shown as soon as it is there | `arriving::a_picture_that_has_not_come` |

## On a phone

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| PH-01 | It opens on the library, and every step has a way back | Library, a list, a note, back twice | Each step shows, and back goes to the one before | `phone::it_opens_on_the_library_and_every_step_goes_back` |
| PH-02 | What was read last | Press a note under Recent | It opens, and back is the library | `phone::what_was_read_last_is_one_press_away` |
| PH-03 | Swipe back | From the left edge: a little and let go, more than a third, a short quick one, and in the library | A little springs back, the other two go back, the library stays | `phone::a_finger_from_the_edge_goes_back` |
| PH-04 | The screen below | Pull halfway, then the phone takes the finger | The screen under it follows the finger. When the phone takes the finger, the note comes back | `phone::the_screen_below_shows_while_a_finger_pulls` |
| PH-05 | A list keeps its place | Scroll, open a note, go back | It is where it was | `phone::a_list_stays_where_it_was_read` |
| PH-06 | An empty new note | New note and back, once with nothing and once with a word | The empty one is gone, the other one is kept | `phone::an_empty_new_note_is_not_kept` |
| PH-07 | The tools | Checklist, back to text, heading, insert | Each line changes, insert makes a line and opens the menu | `phone::the_tools_change_the_line` |
| PH-08 | The tools before a press in the note | Open a note, press List, type | The words go to a new line at the end | `phone::tools_work_before_the_words_were_touched` |
| PH-09 | The second page of tools | Pull the bar halfway or press the arrow, then indent, undo, redo, move up and down, and back | Seven tools and then six, never half of one. Each does what it says | `phone::the_tools_to_the_side_undo_indent_and_move` |
| PH-10 | A menu is a sheet | Open More, pull it down a little and far, press above it | It is as wide as the screen, springs back or goes down, and the press above does nothing else | `phone::a_menu_comes_up_as_a_sheet_and_goes_down_with_a_finger` |
| PH-11 | A finger held on a note | In a list, then Move to Trash and Undo | The menu comes up, the note doesn't open, Undo brings it back | `phone::a_finger_held_on_a_note_opens_its_menu` |
| PH-12 | Trash from a note | Its screen goes, the next note doesn't open by itself | The list shows, with Undo | `phone::a_note_moved_to_the_trash_goes_off_the_screen` |
| PH-13 | The keyboard | The tools stand on it, the line being written shows, a sheet has room | Nothing that is needed is under the keyboard | `phone::the_keyboard_leaves_room_for_the_line_and_the_tools` |
| PH-14 | Search | Find a note from the library, then back | The note opens, and back is the library | `phone::search_opens_what_was_found_and_comes_back_to_where_it_was` |
| PH-15 | An app | Kanban from the library, a card, back, back | Back is the board, then the library | `phone::an_app_opens_a_note_and_comes_back_to_the_app` |
| PH-16 | Kanban | Move a card with its button, pull the board a column to the side | The card is in the next column, the board stops at a column | `phone::a_card_moves_with_a_press_and_the_board_goes_a_column_at_a_time` |
| PH-17 | Calendar | Press a day with notes, then New note there | A sheet with that day's notes, nothing is made by the press, the new note has that day | `phone::a_day_of_the_calendar_says_what_is_on_it` |
| PH-18 | A link to another note | There, back, and round in a circle | Back is the note before, and the way back doesn't grow | `phone::a_link_to_another_note_goes_there_and_back` |
| PH-19 | Back on Android | It closes a menu first, then leaves the note, and can be given up halfway | One thing closes at a time, and giving up changes nothing | `phone::the_way_back_of_android_closes_what_is_open_first` |
| PH-20 | Scrolling | Start on a folder, a note and to the side | It scrolls, and nothing is picked up | `phone::a_finger_scrolls_wherever_it_starts` |
| PH-21 | Large enough for a finger | Every button in the library, a list, a note, a menu and the apps | None is smaller than a finger needs | `phone::what_can_be_pressed_is_large_enough_for_a_finger` |
| PH-22 | Every size | 320 by 568, on its side, and 430 by 932 | Everything fits, and the buttons are on screen | `phone::a_phone_on_its_side_and_the_smallest_one_still_fit` |
| PH-23 | Canvas with fingers | Pull the page, pinch, press a card, give it another color, pull it, duplicate it, swipe back | The page moves and grows, nothing on it does. The card's bar is whole, one line, and large enough. Back is the library | `phone::a_canvas_with_fingers` |
| PH-24 | The shortcuts on a small screen | Open the window, choose another place, close it | One column, the places in a row above the list. Nothing is cut off | `phone::shortcuts_can_be_read_on_a_small_screen` |
| PH-25 | Drag a folder with a finger | Hold one, then carry it onto another, and between two | It is in the hand after a moment, with a small knock. A line or a frame shows where it goes, and Undo brings it back | `fingers::a_folder_is_carried_into_another_and_between_others` |
| PH-26 | Drag a section with a finger | Hold a title, carry it above another, then a folder into it | It moves with its folders, and the folder changes section | `fingers::a_section_is_carried_with_its_folders` |
| PH-27 | Hold and let go | Hold a folder or a note and let go without moving | Its menu opens, as before | `fingers::letting_go_without_moving_opens_the_menu` |
| PH-28 | Drag a note into a folder | Hold one in a list and move it. Let go on a folder, then once above the tray | The folders come up from the bottom. It goes there with Undo, and above them nothing happens | `fingers::a_note_is_carried_to_a_folder_in_the_tray` |
| PH-29 | Drag several notes | Choose three, hold one of them and carry it to a folder | All three go there | `fingers::several_notes_go_together` |
| PH-30 | Hold it at the edge | Carry a folder to the bottom of a long library and wait, then go to the middle | The library scrolls under the finger, and stops in the middle | `fingers::the_library_scrolls_while_something_is_held_at_its_edge` |
| PH-31 | Drag a card | Hold a card at the right edge, then let go over the next column | The board goes on by one column and waits. The card is there | `fingers::a_card_goes_to_the_next_column_and_the_board_comes_along` |
| PH-32 | Drag an entry to a day | Hold one that is coming up, let go on a day of the month | It has that day and keeps its hour, with Undo | `fingers::an_entry_goes_to_another_day` |
| PH-33 | Drag a line | Hold the box, dot or number of an item and carry it past another | It goes there, undo brings it back, and a short press still ticks | `fingers::a_line_of_a_list_is_carried_by_its_box` |
| PH-34 | Drag a task to a day | Hold a task on the Tasks page and carry it to a day, then hold it and let go | The days come up when it moves, and it has that day. Without moving its window opens | `fingers::a_task_is_carried_to_a_day` |
| PH-35 | A folder shows its calendar | Open a folder, press Calendar under its name, Show all, then back | The month has only this folder and says so. Show all has every folder. Back is the folder | `phone::a_folder_shows_its_calendar_and_back` |
| PH-36 | A page without a note | The open note goes away | It says that no note is open, with a way back and New note | `phone::a_page_without_a_note_says_so_and_leads_on` |

## Installing and updating

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| UPD-01 | The install line | Paste it into a terminal | Sandstone is in the menu with its icon, under Office, with Quick note, and opens. The licences are there. After an update all of it still is | `window::updates_when_asked` |
| UPD-02 | Restart to update | A new version is out, press Restart to update | The new version opens and every word is there | `window::updates_when_asked` |
| UPD-03 | Updating on the way out | A new version is out, write and close the window | The new version is in place and every word is there | `window::updates_when_closed` |
| UPD-04 | A version that isn't ours | A list that somebody changed | It is refused and the old version stays | `window::refuses_a_version_without_our_signature` |
| UPD-05 | Names of keys | Look at the shortcuts on Linux and on a Mac | Ctrl K on one, ⌘K on the other | `unit::keys::tests::keys_are_written_as_each_computer_does` |
| UPD-06 | Help on a server | `sandstone --help` where there is no screen | It says what it can do, and opens nothing | `details::it_says_what_it_can_do_without_a_screen` |
| UPD-07 | Licences | Pack the app | Every library in it has a licence we allow, and the file that comes with the app names it. Our own parts are not in it | `packing::every_library_has_a_licence_we_allow` |
| UPD-08 | A copy you built yourself | Build one with `bin/mac`, then release a newer version | It stays as it was built, with its changes and its server. The button to look for updates says that this copy doesn’t update itself | `packing::only_copies_we_give_out_update_themselves` |
| UPD-09 | What is public | List every file in the repository | Nothing that a build leaves, no notes and no settings with keys | `packing::nothing_a_build_leaves_is_in_the_repository` |
| UPD-10 | An entry in the menu that you wrote | Write your own for Sandstone, then start it | It is left as it is. Only the one that the install line made is put right | `packing::only_our_own_place_in_the_menu_is_put_right` |
| UPD-11 | It can be built for a phone | Change what the app asks of its updating | The part for phones, which this computer never builds, has it too | `packing::the_phone_has_all_that_the_app_asks_of_updating` |
| UPD-12 | Nothing personal in the files for people | `bin/pack`, then look for the home folder of this computer in the program | It is in none of them, and packing stops if it is | `packing::what_people_download_names_no_computer` |
| UPD-13 | Files that GitHub built | Pack the app without saying which server | It talks to ours. A copy you build yourself has none until you name one | `packing::what_people_download_knows_our_server` |
| UPD-14 | Nothing personal in the public code | Look into every file, also zipped ones, for the home folder of this computer | It is in none of them | `packing::no_file_names_the_folders_of_this_computer` |

## On Windows

`tools/windows-check.ps1` plays the ones without a test on a Windows computer that has no Sandstone, and GitHub does it for every change on Windows. All other tests run there too.

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| WIN-20 | An agent on Windows | It asks the open app for something | There is no socket there. It finds the way in from a file that only this person can read, and both ends show that they know what is in it | `unit::agents::near::tests::who_can_read_the_notes_gets_in` |
| WIN-21 | Another program on the same computer | Finds the port and sends something | It stays outside | `unit::agents::near::tests::who_does_not_know_the_secret_stays_out` |
| WIN-22 | A program that pretends to be Sandstone | Waits where Sandstone was, also one that says back what it hears | The agent tells it nothing | `unit::agents::near::tests::nobody_else_is_taken_for_sandstone` |
| WIN-23 | A newer Sandstone at the same notes | Close the older one | It doesn't take away the way in to the newer one | `unit::agents::near::tests::a_newer_one_is_another_file` |

What the script plays:

| Code | Expected |
|---|---|
| WIN-01 | The installer finishes without asking for anything |
| WIN-02 | It is in the Start menu |
| WIN-03 | It is in the list of apps, with its version and who made it |
| WIN-04 | It opens a window and stays open |
| WIN-05 | The notes are where Windows apps keep theirs |
| WIN-18 | All of the window is on the screen, also on a small one |
| WIN-19 | The window has the icon of Sandstone, small and large |
| WIN-06 | An agent's call reaches the open app and comes back |
| WIN-07 | A second start brings the first one to the front instead of opening another |
| WIN-08 | It closes when its window is closed |
| WIN-09 | A call opens it when it is closed, and ends while it stays open |
| WIN-10 | Installing it again over itself works |
| WIN-11 | Taking it off removes the program, the Start menu and the list |
| WIN-12 | The notes are still there afterwards |

`tools/windows-update.ps1` plays what comes with a new version. It needs two versions that are signed with a key made for the test, which the job `update` on GitHub builds.

| Code | Expected |
|---|---|
| WIN-13 | The install line puts it in place |
| WIN-14 | What is typed is in the notes |
| WIN-15 | A new version is fetched while it runs, and is in place after the window is closed |
| WIN-16 | It opens again with every word, and can take the next version too |
| WIN-17 | A list that somebody changed is refused |

## Feedback

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| TELL-1 | Without an account | Press Feedback in the sidebar, write two lines, Send | It arrives once, with the words, the kind, the version and the system, and nothing that says who sent it | `telling::a_bug_goes_out_without_an_account` |
| TELL-2 | Closed by mistake | Write half a sentence, Escape, open it again | The words and the choice are still there, and nothing of it is in the note | `telling::what_was_typed_stays_when_the_window_closes` |
| TELL-3 | Something is missing | Send nothing, a wrong email, 5,001 letters | It says what is wrong and sends nothing | `telling::it_says_what_is_missing` |
| TELL-4 | Offline | Send without a connection, quit, start again with one | It says that it waits, keeps it on the disk and sends it once | `telling::offline_it_waits_also_for_the_next_start` |
| TELL-5 | A server in trouble | It answers 503, then takes it. Another time it refuses with a reason | The same one is tried again. A refused one stays in the window with the reason | `telling::a_server_in_trouble_gets_it_later_and_one_that_refuses_says_why` |
| TELL-6 | A picture | Add a large photo that says where it was taken, take it out, paste one | It is at most 1,800 px and says nothing that can't be seen | `telling::a_picture_goes_along_small_and_without_what_nobody_sees` |
| TELL-7 | Never in the way | Look at the sidebar, wait, find it with the search, send with Ctrl and Return | It is a line over the foot of the sidebar, opens only when asked, and works with keys alone | `telling::it_is_in_the_sidebar_in_the_search_and_never_in_the_way` |
| TELL-8 | A copy without our server | Build it yourself | There is no Feedback in it | `telling::a_copy_without_a_server_has_nobody_to_tell` |
| TELL-9 | Signed in, with the real server | Send with a picture | The email is filled in, and all of it is on the server | `telling::the_real_server_takes_it_from_somebody_signed_in` |

## Counting

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| COUNT-01 | Nothing before OK | A new copy with one note in it, wait, then press OK | The notice is at the bottom of the sidebar. Nothing is sent until OK, then one message with new, week and month | `counting::nothing_goes_out_before_ok` |
| COUNT-02 | Every letter of the message | Count once and look at all that arrived | The five words we say, as JSON, and headers that say no more than Sandstone | `counting::it_says_only_what_we_say_it_says` |
| COUNT-03 | A notice without an answer | Leave it on the screen for a few seconds, then longer, then start again | A few seconds are too short. After ten it counts from the next start and the notice stays | `counting::a_notice_that_was_seen_counts_from_the_next_start` |
| COUNT-04 | Once a day | The same day twice, the next day, a new week, a new month, a year later | One message a day, and only what is new is true | `counting::once_a_day_and_what_is_new_about_it` |
| COUNT-05 | A window behind others | Leave it open behind other windows until the next day, then bring it to the front | It counts when somebody uses it | `counting::a_window_nobody_looks_at_is_not_used` |
| COUNT-06 | Turned off at the notice | Press Turn off and come back days later | Nothing was ever sent, nothing is kept but the answer, and it doesn't ask again | `counting::off_before_the_notice_is_answered` |
| COUNT-07 | Turned off later, and on again | See what is sent, turn the switch off, and on again a day later | The last message as it was sent. Off sends nothing, not even that, and forgets the dates. On goes on from the next day and is never new again | `counting::off_later_and_on_again` |
| COUNT-08 | Without internet | Count with nobody at the other end | Nobody is told. It tries again after half an hour, and it is still the first | `counting::without_internet_it_tries_a_few_times` |
| COUNT-09 | A site that refuses or sends elsewhere | Answer with 500, 200, 302 and 429 | Only 204 counts, nothing is followed, no cookies come back, and four tries are all there are in a day | `counting::only_204_counts_and_nothing_is_followed` |
| COUNT-10 | A site that hangs | Write while it hangs, turn it off meanwhile, close the window | Writing and closing never wait for it | `counting::a_site_that_hangs_holds_nobody_up` `window::counted_once` |
| COUNT-11 | Two windows | The same notes in two windows | One message. Off in one is off in both | `counting::two_windows_count_once` |
| COUNT-12 | An answer in another window | Turn it off in one while the other still shows the notice | It stays off | `counting::a_notice_in_another_window_never_undoes_an_answer` |
| COUNT-13 | A clock that goes backwards | Count, then set the clock back by weeks | Nothing is sent twice, and it goes on the next day | `counting::a_clock_that_goes_backwards` |
| COUNT-14 | Copies that are never counted | One built from the code, and one with DO_NOT_TRACK | No notice, nothing sent, and the window says why | `counting::copies_that_are_never_counted` |
| COUNT-15 | The notice doesn't disturb | The very first screen, then a note, then only the keyboard | No notice before the first note. Tab and Enter reach its buttons | `counting::the_notice_waits_for_the_first_note_and_works_with_keys` |
| COUNT-16 | What we count | See what is sent on the notice, and the menu under Saved | Both open the window with the message and the switch. The menu ends with the version | `counting::what_we_count_is_found_and_in_the_menu` |
| COUNT-17 | Packing turns it on | bin/pack and bin/mac | The files for people have the address, our own builds don't | `counting::only_what_we_pack_for_people_is_counted` |
| COUNT-18 | Counted in a real window | A stand-in for the website, press OK, close, start again | One message, and the notes are as they were | `window::counted_once` |

## Drawing

| Code | Scenario | Steps | Expected | Checked by |
|---|---|---|---|---|
| DRAW-01 | Nothing old stays on screen | Use the app for a while | Each picture is the same as one drawn from nothing | `painting::a_partial_repaint_draws_what_a_full_one_does` `painting::child_session` |
| DRAW-02 | Pictures without the plan | Take the pictures for the website with SANDSTONE_ALONE=1 | Nothing about sharing, syncing, news or other people | `details::pictures_without_a_server_show_nobody_else` |
| DRAW-03 | The logo | Look at the first page, the icon of the app and the one on a phone | Everywhere the arch has its three layers, and the old whole one is nowhere | `details::the_logo_is_the_same_everywhere` |

## By eye, before a new version

No program can tell whether something looks right. `target/debug/sandstone --snap out.png --scene NAME --settle` takes the
pictures, and `src/sample.rs` lists the names. Look at light and dark.

| Look at | Scenes | What to look for |
|---|---|---|
| Vim | `light-vim` `dark-vim-visual` `light-vim-lines` `light-vim-insert` `light-vim-count` `light-vim-seek` `light-vim-quiet` `light-vim-long` | The cursor covers one letter and can be read. The mode has its colour, and doesn't fade |
| First page and import | `light-first` `dark-first` `light-bring` `light-bringing` `light-bring-left` `dark-bring-none` | Words wrap, nothing is cut off |
| Apps | `light-apps` `light-kanban` `dark-kanban` `light-calendar` `dark-calendar` `light-tasks` `dark-tasks` `light-rows` `dark-rows` `light-offer` | Names and dates aren't cut off where there is room, colours can be told apart |
| Canvas | `light-canvas` `dark-canvas` `light-canvas-arrow` `light-canvas-shapes` `dark-canvas-shapes` `light-canvas-lines` `light-canvas-empty` | Arrows go around things, the bar covers nothing that matters, logos can be seen in the dark |
| Agents | `light-agents` `dark-agents` `light-agents-none` `dark-agents-paused` `light-agents-acts` `light-agents-log` `light-agents-connect` `light-ask` `dark-ask` | Nothing is cut off, and the card says plainly what changes |
| Files | `light-see-words` `dark-see-words` `light-see-sheet` `dark-see-sheet` `light-see-code` `dark-see-code` `light-see-pages` `dark-see-pages` `light-see-picture` `light-see-first` `light-see-sound` `light-see-film` `light-see-pdf` `light-see-zip` `light-see-not` `dark-see-runs`, also at `--size 390x844` | Words wrap, columns are wide enough, nothing under the size buttons that matters |
| Shortcuts | `light-keys` `dark-keys` `light-keys-changed` `light-keys-find` `light-keys-writing` `light-keys-vim` | Keys that go together stand together, others apart |
| Real windows | `target/regression/*/` after a full run | The same as the scenes, and nothing cut off |
| Narrow | Any scene with `--size 640x420` | Nothing over anything else |

## By hand, on real devices

Not done yet on any of them. Write the date and version here when it is.

| Where | Do | Expected | Done |
|---|---|---|---|
| Mac | The install line in Terminal | Sandstone is in Applications and opens without a warning | |
| Mac | Control Option Q in another app | The quick note opens over it | |
| Mac | Vim with Control D, U and R, signs typed with Option, a dead key | They do what they do on Linux | |
| Mac | Copy a picture and a table to and from Notes and Safari | They come through | |
| Mac | Import notes, Apple Notes, with folders in folders and a picture | The Mac asks once, then every note is there | |
| Mac | Give a task a time two minutes from now, allow notifications, quit Sandstone and wait. Then press Done, and the notification of another one | It comes with Sandstone closed. Done ticks it, and pressing opens the note at the task | |
| Android | The same, then restart the phone before one is due | It comes also after the restart | |
| Mac | Restart to update | The new version opens and every word is there | |
| Hyprland | Drag a note to a folder, right click the icon, Quick note | It moves, the small window opens | |
