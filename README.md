<img src="crates/app/assets/icon.png" width="72" alt="">

# Faxina

[![CI](https://github.com/Marcus-Boni/faxina/actions/workflows/ci.yml/badge.svg)](https://github.com/Marcus-Boni/faxina/actions/workflows/ci.yml)

A disk cleaner for developers on Windows. It finds the caches your dev tools leave behind, tells you what each one costs to rebuild, and deletes only what you confirm. *Faxina* is Portuguese for a thorough house cleaning.

[Português](README.pt-BR.md)

## Download

Get `faxina-vX.Y.Z-windows-x64-setup.exe` from [Releases](https://github.com/Marcus-Boni/faxina/releases) and open it. It needs no administrator. To use Faxina without installing, get the zip, extract it and open `faxina.exe`. Version 0.10.0 and earlier have only the zip. The program is not code-signed, so Windows may show a SmartScreen warning the first time. To check that the file came from this repository:

```powershell
gh attestation verify faxina-v0.11.0-windows-x64-setup.exe --repo Marcus-Boni/faxina
```

To remove it, uninstall Faxina in Windows Settings, or delete the extracted folder if you used the zip. Then delete `%APPDATA%\dev.faxina.app`, where the settings, the cleanup records and the history are. The graphics cache in `%LOCALAPPDATA%\rune\pipeline-cache` is small and shared with other apps made with Rune.

![Cleanup screen, light theme](docs/cleanup-light.png)

## What it does

- **Clean up:** looks for caches from npm, pnpm, uv, cargo, NuGet, Gradle, Electron, Cypress, browsers, editors, coding agents and apps such as Notion, Discord and Teams, plus `node_modules`, `target` and Python environments in idle projects. Each item says what happens after you delete it. Search, sort or hide groups, repeat your last choice, or ask for 10, 20 or 30 GB and let it select from the safest up.
- **Worth a look:** at the end of Clean up, large program folders where nothing has changed for 90 days, even from programs Faxina doesn't know. It only points them out and shows where they are; you decide.
- **Preview first:** you see the exact paths and commands, in the order they will run. Nothing is deleted without the preview and a confirmation.
- **Report:** compares free space before and after. Files in use are kept, and the report names the program holding them.
- **Explore:** shows the largest folders, as a list or as a map with what can be cleaned in blue, and the largest files. A file that appears in several folders counts once, so the number can be lower than in File Explorer.
- **History:** how much each month gave back, what fills up again, what grew the most and, if a drive keeps losing space, about when it will be full. It stays on this computer.
- **Checkup:** on some computers a defect makes Windows keep programs that have already closed, and memory disappears without Task Manager showing why. The checkup opens 20 small processes of Faxina itself, checks whether they left memory and says what to do if they did not. It also shows which programs are using memory now, each one added to everything it opened, and which ones open with Windows. It only reads: it does not close programs or promise to speed up the computer.
- **Limit per folder:** you say after how many days without changes a project counts as idle, with a different number for each folder.
- **Your own rules:** name a generated folder only you know about, such as `obj` next to `*.csproj`. Faxina offers it only in idle projects, only if git ignores the folder and sees the file next to it, and never selected.
- **Move a cache:** if another drive has more free space, shows the command that sends the npm or pip cache there, then finds what stayed behind. Ctrl+K later shows how to bring it back.
- **Keyboard:** Ctrl+K finds any action, except deleting.

When the window opens, Faxina checks GitHub once. If a newer stable version is available, a sidebar link opens the release in your browser. Turn off the check in **Settings → Check for updates at startup**. There are no automatic downloads or telemetry, and no scan data is sent. Cleanup works offline and Faxina does not stay in the tray.

## Command line

It lists and previews, and never deletes. Cleaning always goes through the window.

```powershell
.\faxina.exe list | Out-Host
.\faxina.exe simulate npm pip | Out-Host
.\faxina.exe list --json | ConvertFrom-Json
```

`simulate` without names previews what would come selected. Keep the pipe: without it, the terminal does not wait for the answer. It uses the same settings as the window, including protected folders. Exit codes: 0 worked, 1 failed, 2 unknown command. The full list is in `faxina help`.

## Safety

- Deletion is **permanent**: files do not go to the Recycle Bin.
- Folders you protect in Settings are never touched. The list is checked again at the moment of deletion. It does not cover the Recycle Bin or Docker.
- Items that lose data, such as old chats or the Recycle Bin, never come selected, and "select all" leaves them out.
- Windows, Program Files, Docker and Android virtual disks, and the pnpm store are never deleted directly.
- Administrator permission is requested only for the turbo scan, by a separate process that reads the disk index and exits.

## Build

You need [rustup](https://rustup.rs) and the Visual Studio Build Tools with C++. The right Rust version installs itself.

```powershell
cargo build --release
```

The program is `target\release\faxina.exe`. The first build takes a while because the interface toolkit is built from source.

See [CONTRIBUTING.md](CONTRIBUTING.md) for the code layout and tests, and [SECURITY.md](SECURITY.md) to report a problem privately.

## Credits

Interface built with [Rune](https://github.com/anomalyco/rune). The fast NTFS reader follows ideas from [rsdirstat](https://github.com/rikshot/rsdirstat) (MIT). Licensed under [MIT](LICENSE). Licenses of the software inside it: [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).
