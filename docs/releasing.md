# Releasing

1. Raise `version` in `Cargo.toml` and write what is new in `docs/releases/VERSION.md`.
2. `regression/run` has to pass, `cargo test` on a Mac too, and `tools/random` finds nothing.
   When something about syncing or keys changed, `regression/run --sync` first, it is quicker. And an account of the version before with thousands of notes has to open: `BEFORE=FOLDER cargo test --test safe -- a_large_account_from_before`, where FOLDER is what that version left, with `server.sql` in it. Accounts of all kinds too, a hundred or more: put `tests/data/messy/leaves.rs` into `tests` of the version before, run it with `TO=ALL/NUMBER SEED=NUMBER cargo test --test leaves` and the server of that version, make an empty `files` in each, and then `BEFORE_ALL=ALL SEED=NUMBER cargo test --test safe -- accounts_from_before` here. An odd NUMBER is closed with something that wasn't sent.
3. Commit, then `git tag vVERSION && git push --tags`, in the public repository, where the builds are free. GitHub builds the Mac and Linux files with `bin/pack` and the Windows files with `bin/pack-windows`, which also turn on counting, see docs/counting.md. It plays all tests on Windows too, in `windows.yml`, and those have to pass.
   When GitHub has no Mac free, a job is given up after 15 minutes. `gh run rerun ID --failed` asks again for that one, and `gh workflow run packages.yml -f mac=macos-15-intel` asks for another kind.
   Without GitHub, `tools/older-system FOLDER` and `SYSTEM=FOLDER bin/pack` make the Linux files here, for every system since Ubuntu 22.04 and Debian 12. `bin/release --files target/release-files` takes them from there.
   Play the windows with the packed program: `SANDSTONE_BIN=target/pack/Sandstone/bin/sandstone regression/run --windows`.
4. `bin/release` fetches them, signs the list and puts everything online. Installed copies fetch it within ten minutes and change over when they are closed, or at once with Restart to update.

The key that signs is `~/.config/sandstone-release/seed` on the computer that releases, and nowhere else. Its public half is `assets/update.key`. Whoever loses the key can't update the copies people have, so keep a copy of it somewhere safe.

People install with `curl -fsSL https://usesandstone.com/install.sh | sh`. The script and the addresses are in `sandstone-landing`, the files in the bucket `sandstone-releases`.

A list that is online is never put there again with something else in it under the same version. Copies that saw the first one refuse the second, as if somebody had changed it. Something forgotten goes out with the next version.

On Windows people download `https://usesandstone.com/download/windows`, or paste `irm https://usesandstone.com/install.ps1 | iex`. The installer isn't signed yet, so Windows warns about it. With a certificate `SIGN=1 bin/pack-windows` signs it.

The Mac app is signed without an Apple account. The install line works, because Terminal downloads aren't quarantined, but a zip from a browser would be blocked until there is an account.
