# Contributing

**Something is broken.** Open an issue. Say what you did, what you expected and what happened, with your system and the version from the menu under Saved. Please don't put private notes in it.

**You miss something.** Open an issue too, and say what you want to get done. Many things don't have to be in Sandstone: a [plugin](kit/GUIDE.md) can add a page, a block or a command, and it is yours.

**You want to change the code.** Small fixes are welcome as a pull request. For anything larger, open an issue first, so that you don't work for nothing.

- Every fixed bug and every new thing has a test and a row in `regression/SCENARIOS.md`. `regression/run` plays all of them. It needs `sway`, `grim` and `xkbcli`. The tests of syncing say that they are left out, because the server isn't public.
- Text in the app is short and plain, and everything works with the keyboard, on a small window, and in light and dark.
- New libraries need a licence that `tools/licences.py` allows. Ask first.

By sending a change you say that you wrote it, or may pass it on, and that it can be used under the AGPL, version 3. You also let us use it under other licences, for example to put Sandstone in Apple's App Store, whose terms don't fit the AGPL. It stays your work, and Sandstone stays free software.
