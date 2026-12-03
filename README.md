# BDownloader

[![Support on Patreon](https://img.shields.io/badge/Support%20on-Patreon-F96854?style=for-the-badge&logo=patreon&logoColor=white)](https://www.patreon.com/cw/ahmedanjum30)

**A fast, lightweight download manager for Windows, with macOS on the way.** BDownloader splits each file into several parts and downloads them in parallel over multiple connections, so downloads finish faster and can be paused and resumed at any time.

[![CI](https://github.com/ahmedanjum30/B-Downloader/actions/workflows/ci.yml/badge.svg)](https://github.com/ahmedanjum30/B-Downloader/actions/workflows/ci.yml)
[![License: PolyForm Noncommercial](https://img.shields.io/badge/license-PolyForm%20Noncommercial-blue.svg)](LICENSE)

Free for personal and other non-commercial use. See [License](#license).

**[Download the latest version](https://github.com/ahmedanjum30/B-Downloader/releases/latest)** for Windows 10 and 11, or get it from the [Microsoft Store](https://apps.microsoft.com/detail/9ndm855xc7fc) (Windows 11). On a Mac with Apple Silicon (M1 or later, macOS 11 or later), install it with [Homebrew](#macos).

## Features

- **Multi-connection downloads.** Each file is split into parts that download in parallel, starting with one connection and adding more while the server keeps up. When a part finishes, its connection takes over half of the biggest remaining one, so no connection sits idle.
- **Pause and resume**, including after closing the app, a crash or a restart. Expired links can be refreshed and the download continues where it stopped.
- **Browser extension** for Chrome, Edge, Brave, Opera, Vivaldi and Firefox: downloads you start in the browser go to BDownloader, and links get a "Download with BDownloader" right-click entry. Downloads that need a login work, because the browser's cookies come along (they're never saved to disk). Get it from [Edge Add-ons](https://microsoftedge.microsoft.com/addons/detail/kfbjnlpmchkeaphhdeidpdpcomoohdfa) or [Firefox Add-ons](https://addons.mozilla.org/firefox/addon/bdownloader/); for the other browsers, BDownloader walks you through adding it.
- **Video downloads.** A "Download this video" bar appears on videos in web pages, like IDM's: video files and HLS streams (`.m3u8`), including encrypted (AES-128) ones, downloaded over several connections.
- **YouTube**, on youtube.com and in YouTube players embedded in other sites: pick any quality up to 4K, or sound only. Picture and sound are joined into one MP4. No extra programs needed.
- **Torrents.** Magnet links and .torrent files, from the browser extension, the Add download dialog or Windows. Choose which files to download, also later while it runs; files already on disk are checked against the torrent and kept. Finished torrents keep sharing until they've uploaded as much as they downloaded (adjustable in Settings), and the sidebar has a Torrents tab.
- **Sorted by type**, like IDM: downloads go into Compressed, Documents, Music, Programs and Video folders inside your download folder, and the sidebar lists each kind.
- **Download queue with a scheduler.** Choose "Download later" to queue a download, then start the queue by hand or every day at a set time (and stop it at another), a few downloads at a time.
- **Speed limits** for all downloads together, from the top bar, and for any single download, from its details. Both apply at once.
- **Sleep or shut down when done**, with a 60-second countdown you can cancel.
- **Optional integrity check.** Verify a finished file's MD5 or SHA-256 checksum.
- **Stays out of the way.** Runs in the tray, uses little memory while idle, and updates itself.
- **Native and lightweight.** Written in Rust with the [iced](https://iced.rs) GUI toolkit; the installer is about 6 MB. No bundled browser engine.
- **Modern interface** with dark and light themes, plus hand-drawn ones to add from Settings > Themes (Graphite pencil, light or dark, and Chalk on slate), live speed and time left, and a progress bar that shows what each connection is downloading.

## Installing

Download `BDownloader-Setup-<version>.exe` from [Releases](https://github.com/ahmedanjum30/B-Downloader/releases) and run it. By default it installs for your user only, into `%LOCALAPPDATA%\Programs\BDownloader`, so it doesn't need admin rights; it can also install for everyone on the PC, into Program Files. After that, BDownloader keeps itself up to date (from version 0.1.1 on). For a silent install, run the installer with `/VERYSILENT`.

The [Microsoft Store version](https://apps.microsoft.com/detail/9ndm855xc7fc) (Windows 11) installs without the "Windows protected your PC" warning and is updated through the Store.

### "Windows protected your PC"

Windows SmartScreen shows this for programs that aren't code-signed and that Microsoft hasn't seen many people download yet. BDownloader isn't code-signed yet, so Windows can't name the publisher and says "Unknown publisher". To install it anyway:

1. Click **More info**.
2. Click **Run anyway**.

The installer on the Releases page is built by this repository's [release workflow](.github/workflows/release.yml) from the source you see here. To check that your download is that file, compare its SHA-256 (`Get-FileHash BDownloader-Setup-<version>.exe` in PowerShell) with `SHA256SUMS.txt` on the same release. Updates that BDownloader installs itself don't show this warning.

To add the browser extension, open **Browser extension** in BDownloader and follow the steps.

### Uninstalling

Uninstall B-Downloader from Windows Settings > Apps. The website installer's uninstaller also removes what connects browsers to B-Downloader. Your download list and settings stay in `%APPDATA%\BDownloader` in case you reinstall; delete that folder to remove them too.

The Microsoft Store version's data is removed with it, except the browser connection, which Windows keeps because browsers read it. These are all the leftovers, nothing else:

Registry keys (one per browser):

- `HKEY_CURRENT_USER\Software\Google\Chrome\NativeMessagingHosts\com.bdownloader.host`
- `HKEY_CURRENT_USER\Software\Microsoft\Edge\NativeMessagingHosts\com.bdownloader.host`
- `HKEY_CURRENT_USER\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\com.bdownloader.host`
- `HKEY_CURRENT_USER\Software\Chromium\NativeMessagingHosts\com.bdownloader.host`
- `HKEY_CURRENT_USER\Software\Opera Software\NativeMessagingHosts\com.bdownloader.host`
- `HKEY_CURRENT_USER\Software\Vivaldi\NativeMessagingHosts\com.bdownloader.host`
- `HKEY_CURRENT_USER\Software\Mozilla\NativeMessagingHosts\com.bdownloader.host`

Files:

- `%APPDATA%\BDownloader\NativeMessaging\com.bdownloader.host.json`
- `%APPDATA%\BDownloader\NativeMessaging\com.bdownloader.host.firefox.json`

Without the app they do nothing: the browser extension just reports that B-Downloader isn't installed. To remove them all, run this in PowerShell:

```powershell
'Google\Chrome', 'Microsoft\Edge', 'BraveSoftware\Brave-Browser', 'Chromium', 'Opera Software', 'Vivaldi', 'Mozilla' |
    ForEach-Object { Remove-Item "HKCU:\Software\$_\NativeMessagingHosts\com.bdownloader.host" -ErrorAction SilentlyContinue }
Remove-Item "$env:APPDATA\BDownloader\NativeMessaging" -Recurse -ErrorAction SilentlyContinue
```

### macOS

With [Homebrew](https://brew.sh) on a Mac with Apple Silicon (M1 or later):

```sh
brew install --cask ahmedanjum30/tap/b-downloader
```

`brew upgrade` updates it. It keeps its list and settings in `~/Library/Application Support/B-Downloader` and sits in the menu bar when its window is closed. Magnet links and .torrent files open in it from the browser and Finder. For Safari, the extension comes inside the app: see **Browser extension** in B-Downloader for how to turn it on.

To build it yourself instead (you need [Rust](https://rustup.rs/) and Xcode's command-line tools, `xcode-select --install`):

```sh
git clone https://github.com/ahmedanjum30/B-Downloader.git
cd B-Downloader
sh scripts/macos-app.sh --native   # only for this Mac; leave out --native for Apple Silicon and Intel
```

This makes `dist/B-Downloader.app`; drag it to Applications. It's signed ad hoc, not with an Apple Developer ID, so open it the first time with a right-click > **Open**, then **Open**.

Questions or ideas? Ask in [Discussions](https://github.com/ahmedanjum30/B-Downloader/discussions). Found a bug? Open an [issue](https://github.com/ahmedanjum30/B-Downloader/issues).

## Building from source

You need [Rust](https://rustup.rs/) 1.100 or newer.

```sh
cargo build --release
```

The app is at `target/release/BDownloader.exe` (`target/release/BDownloader` on macOS; `scripts/macos-app.sh` wraps it in an `.app`). See [CONTRIBUTING.md](CONTRIBUTING.md) for development details.

## Project layout

| Path | What it is |
|---|---|
| `crates/core` | The download engine (`bdownloader-core`). No UI code. |
| `crates/app` | The desktop app (`BDownloader.exe`), built with iced. |
| `crates/cli` | `bdl.exe`, a small command-line front end for trying the engine without the GUI. |
| `crates/host` | `bdl-host.exe`, the bridge the browser extension talks to (Chrome native messaging). |
| `crates/ipc` | The messages sent to a running app over a named pipe (a Unix socket on macOS). |
| `extension` | The browser extension (Manifest V3). |

## Credits

Icons from [Lucide](https://lucide.dev) (ISC license). The hand-drawn themes use the [Patrick Hand](https://fonts.google.com/specimen/Patrick+Hand), [Kalam](https://fonts.google.com/specimen/Kalam) and [Gochi Hand](https://fonts.google.com/specimen/Gochi+Hand) fonts (SIL Open Font License, in `themes`, downloaded when a theme is added).

## License

BDownloader is source-available under the [PolyForm Noncommercial License 1.0.0](LICENSE). You can use, change and share it for any non-commercial purpose: personal use, hobby projects, study, and use by charities, schools, public research and government organizations.

Commercial use needs a separate license. Please get in touch through [GitHub](https://github.com/ahmedanjum30).
