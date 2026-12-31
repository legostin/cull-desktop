# Working on Cull Desktop

How the app is built, how it works inside and how a version is released. For what it does, see the [README](README.md).

## Build and run

```bash
pnpm install
```

```bash
pnpm dev
```

```bash
CI=true pnpm build
```

```bash
pnpm test
```

The built app is `target/release/bundle/macos/Cull Desktop.app`, the disk image is in `target/release/bundle/dmg/`.

## Structure

- `crates/core`: the core, with no interface. `scan` (traversal with getattrlistbulk), `tree` (the tree and its snapshot), `engine` and `watch` (targeted updates from FSEvents), `junk` and `git` (what can be removed), `clean` (checks and removal), `grow` (folder growth), `kind` (content types and repositories), `history` (SQLite), `layout` (the map).
- `src-tauri`: the window, menu bar icon, notifications, launch at login, background work.
- `ui`: the interface, in TypeScript without frameworks.
- `locales`: translations shared by the window and the menu. To add a language, add a file with the same keys, its code in `src-tauri/src/i18n.rs` and its name in `ui/src/lib.ts`. A test checks that nothing is missing.

## Removal rules

- Only inside the home folder. The exception is apps in `/Applications`, and those only go to the Trash. Top-level folders such as Documents and Library, the contents of `.git` and paths through symlinks are off limits.
- Everything is checked again right before removal: whether it is the same item, whether the folder is stored in git, whether new work has appeared in the worktree.
- Worktrees are never ticked automatically. One with unsaved work cannot be deleted permanently, only moved to the Trash.

## Docker and simulators

- `docker.rs` talks to the engine on this Mac through its socket, never to a remote one. It offers the build cache and images that no container uses, even a stopped one, and asks the engine again right before deleting. Volumes are only shown.
- `simulators.rs` uses `simctl` from the selected Xcode. A running device is never deleted.
- Neither has a Trash, so they are deleted only by the button in their own group. They are never ticked and automatic cleanup skips them.

## Age, search

- `age.rs` hides findings newer than the chosen period. They are not ticked and automatic cleanup skips them. An item with an unknown date counts as new.
- `search.rs` looks through the tree in memory, which holds folders and files from 1 MB. Smaller files are found by the file system itself (`searchfs`), only when asked.
- `look.rs` opens the system Quick Look panel.

## AI agents, apps, cloud

- `agents.rs` knows the folders of Claude, Codex and other agents. Session history is never ticked for cleanup automatically.
- `apps.rs` finds app leftovers by exact identifier. It matches a folder by name only if no other app uses that name. App data stays by default.
- `cloud.rs` copies files to the iCloud Drive folder, waits until macOS reports each one as uploaded, and only then moves the original to the Trash. Repositories and apps are first packed into a single archive by `pack.rs`, which compares it with the folder byte by byte.
- `offload.rs` runs several transfers at once. At most two folders are packed at a time, and uploads do not wait in line. Progress is kept here rather than in the window, so the window can be closed.
- To test transfers without a cloud in a debug build, set `SPACE_SAFER_CLOUD=/folder`. The upload is simulated and no files leave the Mac.

## Cleanup, log, changes

- A worktree is finished when everything is committed and merged (squash merges included), it has no stashes and no files that exist only there, it has not changed for over 3 days and no program is running inside. The check writes nothing to the repository.
- `auto.rs` picks items for automatic cleanup. It is off until you turn it on, runs once a day and only uses the Trash. It leaves out worktrees and their contents, agent sessions and Python environments.
- Everything removed is recorded in the log (`tidy.rs`, table `removed`). Restoring never overwrites anything.
- The forecast appears after 3 days of measurements, the comparison after one day.
- `dupes.rs` reads files only when asked. It does not count APFS clones as copies, and one copy always stays.

## Disk load

- A full scan is needed once, then once a week, and whenever the system loses track of changes.
- While the window is closed, changes collect in memory and changed folders are read every 10 minutes.
- Work a person starts (a scan, cleanup, duplicate search, packing) runs at full disk priority through `sys::Hurry`. Everything else gives way to other apps.
- A snapshot older than a week is shown at once and replaced when the new scan is ready.
- The tree snapshot (about 90 MB) is written at most once a day. History measurements take a few kilobytes every 10 minutes.

## When something goes wrong

A panic stops only the thread it happened in. Its place and message go to `errors.log` next to the settings, on this Mac only. If it hit the disk tree halfway, a full scan follows. Shared state uses `parking_lot` locks, which do not stay poisoned.

Each removed item is written to the cleaning log right away. Quitting waits for the current item. If the list of protected folders cannot be read, nothing is deleted.

## Name

The name people see is set in `productName` (`src-tauri/tauri.conf.json`) and in `safer_core::NAME`, and a test compares the two. Translations and the website use `{app}` in its place. The identifier `app.spacesafer.desktop` is left over from the first name and should not be changed: disk access, settings, history and the log depend on it. Former names are listed in `FORMER` (`access.rs`): the new version closes such a copy and moves it to the Trash.

## Releasing a version

1. Raise `version` in `src-tauri/tauri.conf.json`.
2. `scripts/release.sh "What's new"` builds a signed DMG, an update archive and `latest.json` in `release/`. It publishes nothing itself.
3. Publish the files with the command the script prints at the end.

4. `scripts/cask.sh /path/to/homebrew-tap` updates the Homebrew cask. Commit and push it there.

At launch and once a day the app reads `latest.json` from the latest release, and it installs the update when you press the button. The archive is verified with the update key. The private half of the key is kept outside the repository, in `~/.config/space-safer/update.key`, and its password is in the Keychain. If the key is lost, installed copies can no longer update.

## Testing on a separate folder

`HOME`, `SPACE_SAFER_ROOT` and `SPACE_SAFER_DATA` point the app at another folder. In a debug build, `SPACE_SAFER_SAMPLE` sets the measurement interval in seconds and `SPACE_SAFER_SCRIPT` runs a JavaScript scenario in the window. To keep a test copy from interfering with the installed one, build it with a different identifier: `--config '{"identifier":"app.spacesafer.test"}'`.

## Recordings for the README and website

`ui/demo` opens the real interface on an invented disk, and `record.mjs` records it into `docs/*.gif` and `site/public/media`. It needs Google Chrome, ffmpeg and `playwright-core`:

```bash
PLAYWRIGHT=/path/to/playwright-core node ui/demo/record.mjs
```
