# Releasing

1. Raise `version` in `Cargo.toml` and write what is new in `docs/releases/VERSION.md`.
2. `regression/run` has to pass, `cargo test` on a Mac too, and `tools/random` finds nothing.
3. Commit, then `git tag vVERSION && git push --tags`, in the public repository, where the builds are free. GitHub builds the Mac and Linux files with `bin/pack`, which also turns on counting, see docs/counting.md.
   When GitHub has no Mac free, a job is given up after 15 minutes. `gh run rerun ID --failed` asks again for that one, and `gh workflow run packages.yml -f mac=macos-15-intel` asks for another kind.
   Without GitHub, `tools/older-system FOLDER` and `SYSTEM=FOLDER bin/pack` make the Linux files here, for every system since Ubuntu 22.04 and Debian 12. `bin/release --files target/release-files` takes them from there.
   Play the windows with the packed program: `SANDSTONE_BIN=target/pack/Sandstone/bin/sandstone regression/run --windows`.
4. `bin/release` fetches them, signs the list and puts everything online. Installed copies fetch it within ten minutes and change over when they are closed, or at once with Restart to update.

The key that signs is `~/.config/sandstone-release/seed` on the computer that releases, and nowhere else. Its public half is `assets/update.key`. Whoever loses the key can't update the copies people have, so keep a copy of it somewhere safe.

People install with `curl -fsSL https://usesandstone.com/install.sh | sh`. The script and the addresses are in `sandstone-landing`, the files in the bucket `sandstone-releases`.

The Mac app is signed without an Apple account. The install line works, because Terminal downloads aren't quarantined, but a zip from a browser would be blocked until there is an account.
