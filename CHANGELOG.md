# Changelog

Format: [Keep a Changelog](https://keepachangelog.com). Versions: [SemVer](https://semver.org).

## [Unreleased]

## [0.11.0] - 2026-12-28

To update, close Faxina and open the installer. Your settings and cleanup history stay in your Windows profile. If you used the ZIP, delete its old folder afterwards.

### Added

- An installer, `faxina-v0.11.0-windows-x64-setup.exe`: it needs no administrator, creates the Start menu shortcut and shows Faxina in Windows' list of installed apps. The ZIP is still there, for using Faxina without installing.

## [0.10.0] - 2026-12-28

To update, close Faxina and extract the new ZIP. Your settings and cleanup history stay in your Windows profile.

### Added

- An empty Clean up list has a button that opens Explore.

### Changed

- New icon: the same broom, now solid, with its own drawing for small sizes, so it stays readable in the taskbar and in the Start menu. In the sidebar, Clean up has an icon of its own instead of repeating the broom.
- After a cleanup, the space you got back stays blue on the drive bar, apart from what was already free.
- The delete button and its confirmation say "up to", since the size is an estimate.
- When something is left over, Retry what is left is the main button of the report.
- Quick, Same as last and the space goal share one line in Clean up, and stay in sight while you scroll.

### Fixed

- With nothing to clean, the footer no longer asks you to select items.

## [0.9.0] - 2026-12-28

To update, close Faxina and extract the new ZIP. Your settings and cleanup history stay in your Windows profile.

### Added

- Check again, in the preview: after closing a program, repeat the same preview without going back to the list. Also Ctrl+R.
- When a space goal falls short, Clean up says how much depends on closing open programs.
- The details of the Docker virtual disk show how much its file takes.
- Settings says whether you have the latest version, whether the check failed or is off, and how to update when there is a new one. Ctrl+K finds it by "update".
- Explore offers Scan with permission next to the folders it could not read and, when at least 1 GB is missing, says about how much.
- See in Clean up, in Explore: opens Clean up with only what is in that folder. When a single item explains the blue, its name shows next to the size. The search in Clean up also takes a folder path.
- In History, each item that is on the current Clean up list has a button that opens it there, with its details.
- Back to the list, in the report: returns to what was not cleaned, with nothing selected and without analyzing everything again. It needs a finished analysis and no settings changed since.
- When there are no project folders to search, Clean up says that idle projects were left out and leads to where you choose a folder.
- In Settings, each rule of yours shows what it found, as in "2 projects, 1.2 GB".
- The details of items Faxina only explains show the size of each Rust and Node version, each Android emulator and each system image, largest first.
- The Faxina button on the taskbar shows when it is working, and flashes when an analysis, a scan, a cleanup or a checkup ends while you are in another window. Stopping one yourself doesn't flash.
- Undo, in Settings: removing a project folder, a time limit, a rule or a protected folder leaves a line that brings it back as it was, until you change that list or leave Settings.
- In Explore, Loose files in this folder opens the largest files that are directly in it. With a filter on, Largest files says how many it shows and their total. Ctrl+F goes to the filter and Esc clears it.

### Changed

- Clean up names the program to close in the item's own line, as in "Close first: Microsoft Edge", instead of only in the details and by file name. `close_first` in `faxina list --json` carries the same names.
- The delete button is off when no step in the preview can run.
- Giving up on Retry what is left goes back to the whole list, when it is still valid, instead of only to what was left.
- Same as last time counts two cleanups made from the same analysis as one.
- Scanning a drive again in Explore opens the folder you were in, instead of the root.
- Esc clears the search in Clean up and keeps the cursor there, ready to type something else.

### Fixed

- Closing a program after the preview no longer lets its step run in that cleanup. The preview had said it would be left out and the confirmation did not count it; now you check again or try again first.
- After a scan with permission, Explore no longer blames missing permission for damaged disk records.
- Stopping a scan in Explore, refusing the permission or hitting an error no longer throws away the scan that was on screen.
- Cleaning only Docker no longer offers to "Delete 0 B" or reports 0 B without a word. The preview, the report and the record say that the space stays in Docker's virtual disk, and how much Docker released.

## [0.8.0] - 2026-12-28

To update, close Faxina and extract the new ZIP. Your settings and cleanup history stay in your Windows profile.

### Added

- Checkup screen: tests whether programs that close are really leaving memory. A defect, often in a driver, can make Windows keep them until the computer gets slow, and Task Manager does not show it. Faxina opens 20 small processes of its own, checks whether Windows let them go and, if not, says what to do. It runs only when you ask, needs no administrator permission and closes none of your programs.
- Checkup also shows what uses the most memory. Each program is added to everything it opened, so one that started 50 processes shows up as one line with its total. WSL comes with how to give its memory back.
- Checkup also lists the programs turned on to open with Windows, with how much memory each one was using, and opens the Windows page where you turn them off.
- Clean up finds Cypress versions and the packages Electron and electron-builder download. For Ollama, it shows how much the models take and the command that removes one.
- Faxina notes the free space of each drive at every full analysis. When a drive keeps losing space, History says about when it will be full at that pace, and so does Clean up for the Windows drive. It needs at least five days of analysis over two weeks, a single sudden drop, such as an installed game, is not enough to trigger it, and it starts over after a cleanup gives space back.
- Worth a look, at the end of Clean up: program folders over 100 MB where nothing has changed for 90 days, even from programs Faxina doesn't know. Faxina never deletes them, because they may hold saved games or projects; it shows the folder and what to check.

### Changed

- While an item is being measured again, the list shows the size it had in the last analysis.
- Ctrl+4 now opens Checkup. Settings moved to Ctrl+5.

## [0.7.0] - 2026-12-27

If you use 0.6.0 or earlier, close Faxina and extract the new ZIP to update manually. Your settings and cleanup history stay in your Windows profile.

### Added

- The desktop app checks GitHub at startup and shows a sidebar link when a newer stable version is available. You can turn off the check in Settings. Nothing is downloaded or installed automatically.
- The cleanup report now warns you if the local record could not be saved or is incomplete. You can still review every result on screen and open a partial record.

### Fixed

- Drive discovery and free space checks run off the UI thread. Faxina skips free space checks on mapped network drives and ignores outdated measurements after a cleanup starts.

## [0.6.0] - 2026-12-26

### Added

- Command line that only reads: `faxina list` shows what can be cleaned and `faxina simulate` shows what would be deleted, both with `--json`. There is no command to delete.
- Ctrl+K opens a search with every action except deleting, and Ctrl+1 to Ctrl+4 change screens. The menu shows the shortcut.
- Your own rules, in Settings: a folder name, a file that must sit next to it and the idle days. Faxina looks inside your project folders and offers only what git ignores, when both the project and the folder are idle. It never comes selected.
- Guide to move the npm or pip cache to another drive, when that drive has more free space. You run one command, which also closes the new folder to other accounts; Faxina changes nothing. Ctrl+K later shows how to bring the cache back.
- The npm and pip caches left in the old place after moving are found and can be cleaned.

### Fixed

- When many items lose data, the confirmation scrolls and says how many there are. Before, the ones that did not fit were cut off.

## [0.5.0] - 2026-12-26

### Added

- History: how much each month gave back, what fills up again and what grew the most. It starts with this version and stays on this computer.
- Items that grew say by how much and since when.
- "Quick" and "Same as last time" select a ready-made choice. What loses data or needs your decision never comes back selected.
- Map in Explore: folders as blocks, by size, with mouse or keyboard. The list stays.
- Explore shows in blue what Clean up offers to delete, on the map and on the list. The size is a ceiling ("up to"), because files shared between folders give back less. What loses data is not marked.
- Limit per folder, in Settings: for example, 15 days for tests and 90 for clients. A folder inside a project can only raise the limit of the whole project.

### Fixed

- If the saved settings cannot be read, Faxina says so, selects nothing and offers only projects idle for a year, until you confirm that you checked them. If the file cannot even be opened, it does not clean. Before, it went on as if no folder were protected.
- Changing a setting no longer selects again a safe item you had left out.

## [0.4.0] - 2026-12-26

### Added

- Protected folders, in Settings. Faxina never offers to clean what is inside them and never runs a command that would touch them. The list is checked in the analysis, in the preview and again at the moment of deletion. It does not cover the Recycle Bin or Docker.
- Python environments (`.venv`, `venv`) of idle projects, under the same idle rules as `node_modules`. Only you can select them: they are left out of "select all" and of the space goal. Only environments next to a lock file (uv, Poetry, Pipenv or PDM) are offered, and not if there is a repository inside, or a folder that Python tools do not create at the top, in `Scripts` or in `Lib`. Files you edited inside the environment are not detected.
- Free up 10, 20 or 30 GB on the Windows drive: selects from the safest item to the one that takes more work to rebuild, and says how much is missing when it cannot get there. It never selects what loses data, counts only exact sizes, and can be undone without changing what you had selected.
- Search the list by name, group or project folder (Ctrl+F). The search hides rows but does not change the selection, and the footer says how many selected items are out of view.
- Sort each group by size, name or idle time, hide groups you never use, and switch to a compact list. A hidden group is also left out of the cleanup.
- A bar for every drive with something to clean, so selecting an item on D: shows where the space comes back.

### Changed

- Poetry environments are also left out of "select all", and one with a cloned library inside is no longer offered.
- `pnpm store prune` now runs with the cache folder that Faxina checked, even if pnpm is configured to use another one.

## [0.3.0] - 2026-12-26

### Added

- Settings has a button that opens the page with all versions in your browser. Faxina itself still does not go online.

## [0.2.0] - 2026-12-26

### Added

- Caches of apps made with Electron or WebView2, found by the shape of the folder: Notion, Discord, Teams, Outlook, WhatsApp and others. Logins, messages and settings stay. Content stored for offline use is a separate item and never comes selected.
- Update installers kept by apps, pnpm version lists, NVIDIA shader cache in `LocalLow`, the `next dev` cache, and browsers used by agents through Playwright and idle for over 14 days.
- Old Node (nvm) and Rust (rustup) versions appear with the command that removes them. Faxina does not remove them.
- Each cleanup writes a text record on this computer: what was confirmed, before anything is deleted, and the result of each item. The last 50 are kept. Open it from the report or from Settings.
- The report sums up what failed, what was kept and what did not run, and "Retry what is left" takes only that back to the preview.
- "Detect automatically" brings back the automatic search for project folders.
- Explore: filter the largest files by name or folder, copy a path, and go up a folder with Backspace or Alt+Left.
- Faxina follows the Windows text size and contrast themes.

### Changed

- The analysis is faster: a recent `node_modules` or `target` rules a project out before git runs, each folder is listed once, and the uv cache no longer waits for the projects.
- Changing the idle time or the project folders only looks at the projects again and keeps your other selections. An open preview closes, so nothing is deleted by the old setting.
- While a command's result is being measured, the screen says so.
- Explore keeps the scan of each disk, shows real progress, notices disks that come and go, and lists loose files by size among the folders.
- Keyboard focus follows each stage instead of getting lost, and empty checkboxes have a stronger outline.

### Fixed

- Escape in Explore or Settings no longer discards a preview left open in Clean.
- An internal failure no longer leaves the window stuck. The screen says what happened and the details go to the records folder.

- Cleaning the build cache of an idle project no longer makes the project look active. Its dependencies can leave in the same cleanup, and the project stays in the list.
- An active project inside a git-ignored folder no longer hides the idle repository around it.

### Security

- A link created inside `LocalLow` or an app package, where sandboxed apps can write, cannot lead a cleanup to another folder.

## [0.1.1] - 2026-12-26

### Added

- `THIRD_PARTY_NOTICES.txt`, with the licenses of everything inside the program.
- "Preview" works as soon as one selected item is measured. The preview says how many were left out.

### Changed

- The preview, the cleanup and the report show every fixed disk the cleanup touches, not only the Windows disk.
- Each disk has its own Recycle Bin in the list, so you can empty one and keep the others.
- The list no longer reorders under the cursor while it is being measured. It sorts by size at the end, if you have not selected anything yet.
- The window opens smaller and can shrink to 860 x 480, so it fits small or scaled screens.

### Fixed

- An empty card reader or a locked BitLocker drive no longer blocks cleaning on the other disks.
- Cleaning a Turborepo project removes only `.turbo\cache` and keeps `.turbo\config.json`.

## [0.1.0] - 2026-12-25

First release.

### Added

- Cleanup of development and app caches: npm, pnpm, bun, uv, pip, Poetry, cargo, NuGet, Gradle, Docker, Hugging Face, browsers, editors, coding agents, the temporary folder and the Recycle Bin.
- `node_modules` and `target` of idle projects (30 days by default). Work that is not in git is never offered.
- Preview with every path and command, then a confirmation. Cleanup refuses anything the preview did not show.
- Report with the free space before and after, the files that were kept and the program holding them.
- Explore: the largest folders and files of a drive, with an optional faster scan as administrator that only reads.
- Interface in Portuguese and English, light and dark.

### Known limits

- The program is not code-signed, so SmartScreen may warn on first run.
- Compacting the Docker virtual disk is explained step by step, not automated.

[Unreleased]: https://github.com/Marcus-Boni/faxina/compare/v0.11.0...HEAD
[0.11.0]: https://github.com/Marcus-Boni/faxina/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/Marcus-Boni/faxina/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/Marcus-Boni/faxina/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/Marcus-Boni/faxina/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/Marcus-Boni/faxina/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/Marcus-Boni/faxina/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/Marcus-Boni/faxina/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/Marcus-Boni/faxina/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/Marcus-Boni/faxina/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Marcus-Boni/faxina/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/Marcus-Boni/faxina/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Marcus-Boni/faxina/releases/tag/v0.1.0
