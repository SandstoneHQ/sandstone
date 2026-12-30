# What we count

We want to know how many people use Sandstone, and what for. On a day you use it, a copy that we gave out sends this to `https://usesandstone.com/count`, once:

```json
{"version":"1.1.0","system":"macos","new":false,"week":true,"month":false,"notes":4200,"minutes":35,"apps":["calendar","kanban"],"age":"older"}
```

| Word | What it says |
|---|---|
| `version` | the version of the app |
| `system` | `macos`, `linux` or `android` |
| `new` | this copy has never been counted before |
| `week` | its first time since Monday, in UTC |
| `month` | its first time this month, in UTC |
| `notes` | how many notes you have, without the Trash, rounded. 4,217 is sent as 4,200, and 38 as 40 |
| `minutes` | how long you used it on the last day before this one, in steps of five |
| `apps` | which of our own apps you opened on that day. Plugins that you or others made are never named |
| `age` | `week`, `month` or `older`, for when this copy was first counted |

The message has no ID, no name and nothing from your notes: no titles, folders or tags. Our site adds the numbers to those of everybody else that day and doesn’t keep the message. Besides what every web request needs, the headers say `User-Agent: Sandstone` and nothing else about you. It takes no cookies and follows no redirects. As with any request, the server sees the address it comes from.

## When

- Nothing is sent before you have seen the notice. After OK it may send, and without an answer only from the next start, once the notice was on the screen for ten seconds.
- When a new version says more than the one before, you see the notice again, and nothing is sent or kept until then. If you turned it off, it stays off and you aren’t asked.
- Time counts only while the window is in front and somebody types, clicks or scrolls. After three minutes without that it stops.
- Once a day at most, and only on a day when the window was opened or in front.
- Only the answer 204 counts. After anything else, or without internet, it tries again after half an hour or later, four times a day at most, and never says anything about it. If an answer gets lost on the way back, a copy can be counted twice.
- If the clock was ahead and goes back, it waits for the next day.

## Turning it off

Press Turn off on the notice, or use the switch in What we count, which is in the menu under Saved and in the search. The same window shows the last message exactly as it was sent. When it is off nothing is sent, not even that you turned it off. `DO_NOT_TRACK=1` turns it off as well.

## What stays on your device

Three rows in the table `settings`, which never syncs. `count` is your answer. `used` has the seconds and the apps of today and of the last day before it, until they are sent. `counted` has the day of the last message, the tries of today and the message itself. Both are emptied when you turn counting off. If you turn it on again, the copy isn't called new a second time.

## Which copies

`bin/pack` builds the address in, so the files people download are counted. Everything else is not: what you build yourself with `cargo` or `bin/mac`, tests, pictures, `sandstone call` and the program without a window. An Android app for a store needs the same variable, `SANDSTONE_COUNT=https://usesandstone.com/count bin/android`. Another address in `SANDSTONE_COUNT` when the app starts is for tests.

The code is `src/count.rs`, and the tests are `tests/counting.rs`.
