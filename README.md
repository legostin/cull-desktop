<p align="center"><img src="src-tauri/icons/128x128@2x.png" width="112" alt=""></p>

<h1 align="center">Cull Desktop</h1>

<p align="center"><b>See what fills your Mac, and what can safely go.</b><br>
A small, fast macOS app that maps your disk, explains every item it offers to remove,<br>and warns you when a folder suddenly grows.</p>

<p align="center"><a href="https://github.com/legostin/cull-desktop/releases/latest"><b>Download for macOS</b></a> · <a href="https://legostin.github.io/cull-desktop/">Website</a> · <a href="README.ru.md">Русский</a></p>

<p align="center"><sub>macOS 13 or later, Apple silicon. 13 languages. Signed and notarized by Apple.</sub></p>

![Disk map: opening folders to see what is inside](docs/map-en.gif)

## The whole disk on one map

The bigger the block, the more space it takes. Orange can go, peach needs a look, and protected folders are hatched and carry a lock. Click a block for details, double-click to go inside.

## Clean up without guessing

Every finding says what it is and what happens without it. Things your Mac can recreate are ticked for you. Anything that might be the only copy waits for your decision, and you see the full list before it goes to the Trash.

![Cleanup: opening a group, reading the explanation, moving items to the Trash](docs/clean-en.gif)

What it finds:

- **Caches and build results** of apps, package managers and Xcode, plus the Docker build cache, unused images and old simulators.
- **Local AI models** from Ollama, Hugging Face and LM Studio, each with its own size.
- **Logs**, including large ones inside your projects. If a program is still writing to a log, you see which one.
- **Old screenshots and screen recordings**, installers and large files you have not touched for 90 days.
- **Database dumps, device backups and Xcode archives.** They may be the only copy, so they are never ticked for you.
- **Virtual machines.** Shown so you know where the space went. Remove them in their own app.

Only what you see gets removed. If a tab, a search or a filter hides a ticked item, it stays.

Only want the old stuff? Show what has not changed for a week, two months, a year or any period you like, with separate limits for builds, worktrees and every other kind.

## See your photos and videos, not file names

Click Media on the bar, and your largest photos and videos show up as pictures. Click one to look at it in Quick Look, or send it to iCloud right from there.

![Media: the largest photos and videos as thumbnails](docs/media-en.gif)

## Know what grew, and why

A folder went from 2 GB to 60 GB in a day? Cull Desktop sends a notification that names the folder and what inside it grew. Compare a day, a week or a month, and see when the disk fills up at this rate.

![What changed: a chart of used space and the folders that grew](docs/growth-en.gif)

## Made for people who build things

It understands repositories, worktrees and coding agents. Git worktrees that are committed, merged and idle go with one button, and their branches stay. The ones with work in them are left alone.

![Removing finished worktrees](docs/trees-en.gif)

You also see how much space Claude Code, Codex, Cursor and other agents take. Session history is your data, so it is never ticked for cleanup.

## And the rest of the job

- **Move to iCloud.** Send large files and whole projects, several at once. The original goes to the Trash only after macOS confirms the upload. Quit the app or restart your Mac halfway, and the upload picks up at the next launch.
- **Remove apps with their leftovers.** Documents and settings stay unless you tick them.
- **Search the whole disk.** Large files and folders appear as you type. Press Space to look inside a file without opening it.
- **Find duplicates.** Files are compared by content, and one copy always stays.
- **Clean on a schedule.** Only caches, logs and build results, and only to the Trash. Off until you turn it on.
- **Watch from the menu bar.** Free space at a glance, and charts for the folders you track.

## Careful by design

- **Trash first.** Docker data, simulators and Ollama models are the exception: they are deleted right away, only by their own button. The cleaning log can put items back while they are still in the Trash.
- **Checked twice.** Each item is checked again right before removal, in case something changed since the scan.
- **Protected places.** Keys, passwords, photos and databases are protected from the start. Add your own folders in one click.
- **Easy on the SSD.** After the first scan it reads only what changed, with a full rescan once a week.
- **Private.** The scan stays on your Mac, and the app has no telemetry.

## Get started

1. [Download the latest version](https://github.com/legostin/cull-desktop/releases/latest) and drag it to Applications, or run `brew install --cask legostin/tap/cull-desktop`.
2. Open it and allow Full Disk Access when it asks. Without it, macOS hides Documents, Downloads, Photos and some app data.
3. Look at the map.

---

The recordings show the real interface with sample data: folders, projects and sizes are made up. Built with Rust and Tauri. Want to build it yourself or see how it works? Read [CONTRIBUTING.md](CONTRIBUTING.md).

Released under the [MIT License](LICENSE).
