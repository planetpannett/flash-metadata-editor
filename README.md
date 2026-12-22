<p align="center"><img src="docs/hero.png" alt="Flash Metadata Editor"></p>

<h1 align="center">Flash Metadata Editor</h1>

<p align="center"><b>Batch-edit the titles, track languages, default and forced flags, tags and cover art of your video files, without re-encoding or rewriting them.</b><br>
MKV · WebM · MP4 · M4V · MOV &nbsp;|&nbsp; Windows 10 / 11 &nbsp;|&nbsp; free and open source</p>

---

## What it does

Got a season of episodes where the wrong audio track plays first, the subtitles are marked as the wrong language, or Plex shows a scene-group name as the title? Drop the files (or the whole folder) onto Flash Metadata Editor, say what should change, check the preview and press **Process files**. Every file is fixed in seconds, because only the file's details are changed. The audio and video are never touched.

- **Titles from file names**: build titles like `{show} - S{season}E{episode} - {episode_title}`, read from names such as `The Expanse - S01E05 - Back to the Butcher.mkv`.
- **Tracks by rules**: "when the language is English and the name doesn't contain *Commentary*, make it the default". Rules find the right track in every file, even when episodes have their tracks in different orders. You can also pick tracks by position (Track 1, 2…).
- **Only one default**: making one track the default turns the flag off on the others.
- **Track names, languages, enabled / default / forced flags**, with a searchable list of 8,000+ languages that keeps your favourites and recent picks at the top.
- **Show tags** (show, season, episode, year, genre, description) that Plex, Jellyfin, Kodi and Apple TV read.
- **Cover art** from `cover.jpg` / `poster.jpg` / `folder.jpg` in each file's folder, or one image for all.
- **MKV extras**: chapters, Matroska tags files, attachments (fonts etc.) and extra mkvpropedit parameters.

<p align="center"><img src="docs/files.png" width="49%" alt="Files"> <img src="docs/rules.png" width="49%" alt="Audio rules"></p>
<p align="center"><img src="docs/general.png" width="49%" alt="Title, tags and cover art"> <img src="docs/preview.png" width="49%" alt="Preview"></p>

## Safe by design

- **Preview first**: see exactly what will change in every file (before → after), what's already right, and anything that can't be done for that file type.
- **Undo any batch**: before a file is changed, what's needed to put it back is saved (a few KB, never the video). Recent batches can be undone from *Output & history*.
- **Never rewrites your files**: MKV and WebM are edited in place with MKVToolNix's mkvpropedit. MP4, M4V and MOV are edited directly: the new details are written in place, or, if they don't fit, added at the end of the file. The video data is never moved or copied.
- **Keeps "date modified"** (optional), so Plex doesn't treat edited files as new.

<p align="center"><img src="docs/history.png" width="49%" alt="Output and history with Undo"> <img src="docs/settings.png" width="49%" alt="Settings"></p>

<sub>Pictures are design previews of the app.</sub>

## Fast

- Several files are read and processed at once.
- Folders are searched in the background, and thousands of files scroll smoothly.
- MP4 / MOV files need no outside tools at all.

## Also

- Presets: save a whole set of changes and use it again on the next season.
- Light, dark and auto themes, with the window controls built into the app.
- "Edit with Flash Metadata Editor" in Explorer's right-click menu (any number of files, or folders).
- Taskbar progress and a notification when a batch finishes.
- Checks GitHub for updates, and can download and install them for you.
- Settings are kept in your Windows profile (registry), and can be exported / imported with your presets.

## Install

Download **`FlashMetadataEditor-x.y.z-Setup.exe`** from [Releases](https://github.com/planetpannett/flash-metadata-editor/releases) and run it.

- No admin rights needed: it installs for your user account.
- MKVToolNix is included, so there's nothing else to install.
- Installing a newer version upgrades the old one in place, and also replaces *Flash MKV Editor* (this app's earlier name). Settings carry over.

An `.msi` is attached too, for silent installs: `msiexec /i FlashMetadataEditor-x.y.z-x64.msi /qn`.

## What works with which files

| | MKV / WebM | MP4 / M4V / MOV |
|---|:---:|:---:|
| Title | ✔ | ✔ |
| Track name and language | ✔ | ✔ |
| Default track | ✔ | ✔ (the "enabled" flag, which players treat as default) |
| Forced flag | ✔ | – (no such flag in MP4) |
| Show tags | ✔ | ✔ (iTunes-style) |
| Cover art | ✔ (cover.jpg attachment) | ✔ |
| Chapters, tags files, attachments, extra parameters | ✔ | – |

Options that can't apply to a file are skipped, and the preview says so.

## Building it yourself

Needs [Rust](https://rustup.rs) and, for the installers, the [.NET SDK](https://dotnet.microsoft.com/download) (for the WiX Toolset, installed automatically).

- `build.bat` builds just `FlashMetadataEditor.exe` (MKV files then use an installed MKVToolNix).
- `make-installers.bat` downloads MKVToolNix and builds the `.msi` and `Setup.exe` into `dist\`.
- Every push to GitHub builds the installers too (Actions → latest run → *installers*).

## Credits and licence

Flash Metadata Editor is © 2026 Anthony Pannett, released under the BSD 2-Clause licence (see [LICENSE.txt](LICENSE.txt)).

It began as a modernised take on JMkvpropedit by Bruno Barbieri, a Java front end for mkvpropedit, and has since been rewritten from scratch in Rust with MP4 / MOV support of its own.

MKV and WebM editing uses [MKVToolNix](https://mkvtoolnix.download) by Moritz Bunkus (GPL v2), which is included in the installer as separate programs ([source](https://codeberg.org/mbunkus/mkvtoolnix)).
