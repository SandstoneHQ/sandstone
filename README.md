# Sandstone

Notes, boards, calendars, tasks, tables, whiteboards and people in one app. It is fast, it works offline, and your notes are a file on your own computer. Free, for Mac and Linux.

![A note in Sandstone, with the list of notes beside it](docs/sandstone.webp)

## Install

    curl -fsSL https://usesandstone.com/install.sh | sh

It needs no password and keeps itself up to date. More about it is on [usesandstone.com](https://usesandstone.com).

## What it does

- **Notes** that open at once, with pictures, files, tables, code and links between them. Older versions are kept.
- **Kanban, Calendar, Tasks, Table, Canvas and People** show the same notes in other ways. Drag a card and the note goes with it.
- **Dashboards** in a note, with live numbers from any web API or MCP server.
- **Agents** such as Claude, Codex, Cursor and Copilot read and change notes over MCP. For each folder you choose whether they may read, ask first or change things.
- **Plugins** run in a sealed box and can only do what you allow. All six apps are made with the same kit. [Make your own](kit/GUIDE.md), or give that page to your agent.
- **Moving in** from Notion, Evernote, Obsidian, Apple Notes and Markdown, and out again as Markdown.
- **Vim keys**, 43 themes, and a key for everything.

## Build it

You need Rust 1.99 or newer. On a Mac, `bin/mac` builds it and puts it in Applications. On Linux:

    cargo run                       the app; notes are in ~/.local/share/sandstone/notes.db
    cargo run -- --sample           sample notes, kept in memory only
    cargo test                      the tests

A copy you build doesn't update itself and is never counted.

## What we count

Once a day, on days when you use it, a copy from the install line sends us its version, your system, and whether it is new this week or month. Nothing else, and it says so before the first time. [What is sent, and how to turn it off](docs/counting.md).

## Find your way

| | |
|---|---|
| [docs/code.md](docs/code.md) | what is in which file |
| [docs/editor.md](docs/editor.md) | why the editor is built this way |
| [kit/GUIDE.md](kit/GUIDE.md) | making a plugin |
| [docs/plugins.md](docs/plugins.md) | how plugins work inside |
| [docs/dashboards.md](docs/dashboards.md) | the language of dashboards |
| [docs/measured.md](docs/measured.md) | how fast it is |
| [CONTRIBUTING.md](CONTRIBUTING.md) | bugs, ideas and changes |

## Licence

Sandstone is free software under the GNU Affero General Public License, version 3 ([LICENSE](LICENSE)). Whoever changes it and passes it on, or lets others use it over a network, has to give them their changes under the same licence. The plugin kit in `kit` is under the [MIT licence](kit/LICENSE), so your plugins are yours.
