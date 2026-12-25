# Changelog

Format: [Keep a Changelog](https://keepachangelog.com). Versions: [SemVer](https://semver.org).

## [Unreleased]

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

[Unreleased]: https://github.com/Marcus-Boni/faxina/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/Marcus-Boni/faxina/releases/tag/v0.1.0
