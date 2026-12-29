# Contributing

Issues and pull requests are welcome in English or Portuguese.

## Setup

You need Windows 11, [rustup](https://rustup.rs) and the Visual Studio Build Tools with C++. The right Rust version installs itself from `rust-toolchain.toml`. The first build takes a while because the interface toolkit is built from source.

```powershell
cargo test --workspace
cargo run -p faxina
```

To see a screen with made-up data, without reading the disk:

```powershell
cargo run -p faxina -- --scene limpeza --theme dark
```

The scenes are listed in `crates/app/src/scenes.rs`.

## Rules that do not bend

1. Nothing is deleted without a preview and a confirmation.
2. The list of protected folders is checked at the moment of deletion, not only on screen.
3. Tests that delete work only in temporary folders they create.
4. Each item says what is lost. Items that lose data never come selected.
5. No telemetry or background service. Only the desktop window may check the latest public GitHub release at startup, when enabled. Keep scans, cleanup, CLI and automated tests offline by default.
6. Faxina never closes a program the person opened. The checkup reads, and its conclusion comes only from processes Faxina itself opened. What uses memory and what opens with Windows are shown, never changed.

To preview the update link with simulated versions, use `cargo run -p faxina -- --scene atualizacao --snap update.png`. To exercise the live GitHub request and check the URL emitted by the link, run `cargo test -p faxina update_from_github -- --ignored --nocapture`.

## Testing a release ZIP

Run `./scripts/test-release-zip.ps1 -Archive ./faxina-vX.Y.Z-windows-x64.zip -Tag vX.Y.Z` in PowerShell with the package version. The script runs the extracted binary with isolated settings. Its internal `check-ui` command builds the cleanup screen with sample data and prints the preview button label. It works in release builds without opening a window or scanning the machine. Use the development build for Rune flags such as `--scene` and `--tree`.

## The installer

`scripts/package.ps1 -Tag vX.Y.Z` builds the ZIP and the installer from the release executable. It needs [Inno Setup 6.7](https://jrsoftware.org/isinfo.php). `scripts/test-setup.ps1` installs, updates and removes Faxina for real, so it runs only in CI.

## Where things go

- `crates/disk`: reading the disk, deleting safely, finding who holds a file, the checkup test, what uses memory, what opens with Windows.
- `crates/core`: the catalog, preview, cleanup, report and what the checkup numbers mean.
- `crates/app`: the interface. Colors and spacing follow `DESIGN.md`; every text exists in Portuguese and English.

Commits follow [Conventional Commits](https://www.conventionalcommits.org). Add user-visible changes to `CHANGELOG.md`. After changing dependencies, run `python scripts/notices.py`.
