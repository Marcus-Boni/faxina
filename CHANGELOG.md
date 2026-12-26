# Changelog

Format: [Keep a Changelog](https://keepachangelog.com). Versions: [SemVer](https://semver.org).

## [Unreleased]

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

[Unreleased]: https://github.com/Marcus-Boni/faxina/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/Marcus-Boni/faxina/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/Marcus-Boni/faxina/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/Marcus-Boni/faxina/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Marcus-Boni/faxina/releases/tag/v0.1.0
