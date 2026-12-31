# Bindery

**Bindery** is a fast, native Rust desktop application built with [ModernRust](https://github.com/asteng88/ModernUI) (`egui`) for inspecting, upgrading, and merging multiple **JW Library (`.jwlibrary`)** user-data backups into a single unified **Schema v16** backup ready to re-import into JW Library.

## Features

- **Drag-and-Drop Multi-Backup Merger**: Drop two or more `.jwlibrary` files from any device (Windows, Android, iOS, macOS) into Bindery.
- **Automatic Schema Upgrading**: Dynamically inspects older JW Library SQLite schemas (v5–v15) and upgrades every record cleanly into the latest **Schema v16** format (`PRAGMA user_version = 16`, `grdb_migrations`, triggers, indexes, `default_thumbnail.png`, and SHA-256 verified `manifest.json`).
- **Smart Deduplication & Conflict Resolution**:
  - Deduplicates `Location`, `UserMark` (highlights), `BlockRange`, `Note`, `Tag`, `TagMap`, `Bookmark`, `InputField`, `IndependentMedia` (by content hash), and `PlaylistItem` trees.
  - Three conflict resolution modes: **Newest Wins**, **Keep Both** (preserves both conflicting notes under a new GUID with device label, or assigns an open bookmark slot), and **List Order Priority**.
  - Automatic `TagMap` position re-compaction and full `PRAGMA integrity_check` + `PRAGMA foreign_key_check` verification before packaging.
- **Interactive Preview**: Browse and search unified notes, inspect per-backup stats, and review detected conflicts before exporting.
- **11 Fluent & Semantic Themes**: Powered by `ModernRust`.

## Install

**Linux & macOS:**
```sh
curl -fsSL https://raw.githubusercontent.com/asteng88/Bindery/main/install.sh | sh
```

**Windows (PowerShell):**
```powershell
irm https://raw.githubusercontent.com/asteng88/Bindery/main/install.ps1 | iex
```

To uninstall:
- **Windows:** Settings › Apps › Installed apps › `Bindery`, or `$env:BINDERY_UNINSTALL = '1'; irm https://raw.githubusercontent.com/asteng88/Bindery/main/install.ps1 | iex`
- **Linux / macOS:** `curl -fsSL https://raw.githubusercontent.com/asteng88/Bindery/main/install.sh | sh -s -- --uninstall`

## Usage

### Desktop GUI
```bash
cargo run --release
```

### CLI Mode
```bash
# Inspect one or more .jwlibrary files
bindery --inspect backup1.jwlibrary backup2.jwlibrary

# Merge backups into a unified Schema v16 archive
bindery --merge backup1.jwlibrary backup2.jwlibrary -o merged.jwlibrary --policy newest --device Bindery
```

## Legal & Trademark Disclaimer

- **No Affiliation:** Bindery is an independent, unofficial software utility and is **not affiliated with, endorsed by, sponsored by, or associated with** the Watch Tower Bible and Tract Society of Pennsylvania, Watchtower Bible and Tract Society of New York, Inc., Christian Congregation of Jehovah's Witnesses, International Bible Students Association, or any of their affiliates.
- **Trademarks:** "JW Library", "JW.ORG", and "Watchtower" are trademarks or registered trademarks of the Watch Tower Bible and Tract Society of Pennsylvania. References to "JW Library" and `.jwlibrary` are used solely for descriptive interoperability purposes (nominative fair use).
- **No Copyrighted Material:** Bindery contains no copyrighted publications, media, or proprietary code from JW.ORG or JW Library. It operates 100% locally on personal user-data backup files provided by the user.
- **As-Is / No Warranty:** Provided "AS IS" without warranty of any kind. Always retain copies of your original backup files before merging or importing.

---
*Made by **[Station88 - Andrew Thomas](https://station88retro.com)** · Copyright © 2026 Station88 - Andrew Thomas · [station88retro.com](https://station88retro.com)*

