# Dashboards in Sandstone

A dashboard is a block in a note. It is written in a few lines of text, and Sandstone draws it. This page is the whole
language. It is written so that you can also give it to an AI and say what you want to see.

If you are an AI: answer with one dashboard in a code fence that starts with ```` ```dashboard ````, and nothing in it
that is not on this page. Never put a key, a token or a password in it. Sandstone asks the person for that and keeps it
on their device.

```dashboard
dashboard "Cold email" {
  refresh 15m

  from mail "Email tool" { get https://api.example.com/stats?days=14 }

  number "Sent today" { show today.sent; was yesterday.sent }
  number "Bounced"    { show today.bounced; was yesterday.bounced; good down }
  bar "Sent by day"   { rows days; x day; y sent }
  table "Campaigns" {
    rows campaigns
    column "Campaign" name
    column "Replied" replied / sent format percent
  }
}
```

## How it is written

- One thing on a line, or several with `;` between them. What belongs to something goes between `{` and `}`.
- Text is in double quotes. `{value}` inside a text puts a value there: `"{sent} emails"`.
- `//` starts a comment.
- Numbers may have a unit: `15m`, `2h`, `1d`, `12%`, `3k`, `1.5M`.

## Where the numbers come from

`from name "What people call it" { … }`. The name is how you speak of the data below. With one `from`, you can leave the
name out: `sent` instead of `mail.sent`. Up to twelve.

| Line | What it does |
|---|---|
| `get https://…` | Asks a web address. The answer is JSON, or a sheet as CSV whose first row has the names |
| `post https://…` and `json { … }` | Sends JSON and reads the answer |
| `header "Name" "value"` | Something the service wants to know that is no secret |
| `key bearer`, `key basic`, `key header "X-Key"`, `key query "api_key"` | How the key is sent. Without this line it is `bearer`. The key itself is never written here |
| `key bearer of "Work"` | Which key, when somebody has more than one for the same service |
| `mcp https://…` and `tool name { days 7 }` | Asks an MCP server with a tool. The person signs in when it wants that |
| `notes "Folder"` | The notes of a folder and what is in it. Without a name, all in this space |
| `tasks "Folder"` | The checkboxes in those notes |
| `table` | The table above it in the same note |
| `json { … }` or `json [ … ]` | Data written right here |

Values in an address go between brackets: `get https://api.example.com/days?from={date(-30)}&to={date(0)}`.

`refresh 15m` says how often it asks again while the note is open. The least is 30 seconds. Without it, it is 15 minutes.

A note has `title folder status date tags people created edited preview link`. A task has `text done date late note folder
link`. Dates are written `2026-12-28`.

Only addresses on the internet that begin with `https://` are asked, straight from the person's device. On each device
the person allows it once. If a line in `from` changes, they are asked again. MCP tools that don't say they only read
need a second yes.

## Tiles

Tiles stand on a page of twelve parts. `width 6` is half of it. On a phone they go under each other.

| Tile | Lines it takes |
|---|---|
| `number "Title" { … }` | `show value`, `was value` for the change since then, `goal value`, `trend list` for a small line, `good down` when less is better and `good none` when it is neither, `format` |
| `progress "Title" { … }` | `show value`, `goal value`, `format` |
| `line`, `area`, `bar`, `stacked` | `rows list`, `x field`, `y field, field` with a name before each if you like: `y "Opened" opens, "Sent" sent`, `goal value`, `format`, `high 240` |
| `rank`, `pie`, `funnel` | `rows list`, `by field`, `show field`, `sort value`, `most 8`, `format` |
| `heat` | `rows list`, `x field`, `y field, field`. Each field is a row |
| `table "Title" { … }` | `rows list`, `column "Name" value format percent`, `sort value`, `most 20` |
| `list "Title" { … }` | `rows list`, `show value, value`, `link address`, `most 6` |
| `words "Heading"`, `note "Text"` | A heading and a line of text |
| `card "Title" { … }` | A frame around anything else |

All of them also take `note "Small words"`, `width 1..12`, `color blue` and, for when there is nothing, `empty "Words"`.
Charts without `x` and `y` find a name and the numbers by themselves.

Formats: `plain compact percent usd eur gbp bytes ms`, or a number for how many digits stand after the point. Percent is for shares: `replied / sent`.

Colours: `blue orange aqua yellow pink green violet red` for things, `ink soft line wash paper accent` from the theme,
`good bad warn`, or one of your own such as `"#e8590c"`.

## Values

- Fields: `a.b`, `a["with spaces"]`, `list[0]`, `list[-1]`. A field of a list is that field of each: `days.sent`.
- Signs: `+ - * / %`, `== != < <= > >=`, `and or not`, `a ?? b` for b when a is nothing.
- `let rate = replied / sent` names a value. `let half(n) = n / 2` makes a function.
- `yes`, `no`, `nothing`.

Functions about a list look at each row, whose fields are names there, and the row itself is `it`:

- `where(list, done and late)`, `each(list, sent * 2)`, `sort(list, date)`, `group(list, state)`. A group has `name`,
  `count` and `rows`.
- `sum avg min max count` of a list, or of something in each row: `sum(days, sent)`, `count(tasks, late)`
- `first last reverse take(list, 5) take(list, -5) len range(7)`

Others: `round(n) round(n, 2) floor ceil abs sqrt sin cos clamp(n, 0, 1) if(test, a, b) has(list, x) lower upper human("open_rate")
cut(text, 40) format(n, "usd") day("2026-12-28") date(-7) ramp(0.5) series(2)`. `date(0)` is today, and `zone()` is where the
person is, such as `Europe/Berlin`, for a service that has to know when their day begins.

## Your own drawing

When no tile fits, draw it: `row`, `column`, `box`, `text`, `icon`, `dot`, `rule`, `space`, and `layer 300 100 { … }` for a
sheet where things have places: `stroke [[0, 10], [50, 4]]`, `shape [[…]]`, `arc 0 0.75`, and any of the others with `x` and `y`.

Say more about each behind it: `w h grow gap pad fill border color radius size weight bold mono wrap lines align across
opacity tip label link r thick dash x y`. A `link` begins with `https://`. One to another service than those the dashboard
asks shows its whole address before the browser opens.

```dashboard
dashboard "Seats" {
  from rooms { json [ { "name": "Studio", "people": 6, "seats": 8 }, { "name": "Library", "people": 2, "seats": 4 } ] }

  component room {
    prop name
    prop people = 0
    prop seats = 1
    box pad 14 radius 10 fill wash grow 1 gap 8 {
      text name bold
      row gap 5 wrap { for i in range(seats) { dot r 6 color if(i < people, "accent", "line") } }
    }
  }

  row gap 10 wrap { for r in rooms { room name r.name people r.people seats r.seats } }
}
```

`if`, `else if`, `else`, `for x in list` and `for x, i in list` work everywhere. `slot` in a component is where its block goes.
