# Roockrift (RIFT) — Revision Inspector for Tables

*See what changed.*

RIFT compares Excel and CSV files on your Mac and highlights changes even when rows move.

Somebody sent you `BoQ_final_v3_REALLY_final.xlsx` and swears only "a couple of lines" moved. RIFT puts the old file next to the new one and shows every added, removed and edited row, even when the rows were shuffled around. It runs offline, so your spreadsheets never leave the machine.

By **deroock** · Engine `rift-core` · macOS 13 or later on Apple Silicon (arm64)

![Start screen: choose a Before and an After file](docs/screenshots/start.png)

![Review screen: added, removed and modified rows, with a renamed column detected](docs/screenshots/review.png)

## Install

> [!WARNING]
> **Use at your own risk.** RIFT is a hobby project at version 0.1.0. It is ad-hoc signed, not notarized by Apple, and comes with no warranty or support. It only reads your files and never edits them, but check anything important against the originals before you rely on a result.

1. Download `Roockrift-0.1.0-macos-arm64.zip` from [Releases](https://github.com/firdausderoock/roockrift/releases).
2. Unzip it and drag **Roockrift.app** into **Applications**.
3. Open it. macOS will refuse the first time, because Apple has not notarized the app. Go to **System Settings › Privacy & Security**, scroll down and click **Open Anyway** next to the Roockrift message, then confirm.

   From Terminal, this does the same thing:

   ```sh
   xattr -dr com.apple.quarantine /Applications/Roockrift.app
   ```

4. Press **Try example** to see a comparison before you use your own files.

To uninstall, drag Roockrift.app to the Bin and delete `~/Library/Application Support/dev.deroock.roockrift`.

Intel Macs, Linux and Windows are not supported yet.

## Build from source

Tested toolchain: Xcode Command Line Tools, Node.js 26.15.0 (arm64), npm 11.21.3, Rust and Cargo 1.100.1 (`aarch64-apple-darwin`). See [Mac setup and verification](docs/macos.md) for prerequisites and checks.

```sh
npm ci
npm run tauri -- dev
```

Choose **Try example**. RIFT matches `Site` and `SKU` in [two inventory files](fixtures/example). `A / 001` changes from 2 to 3 units. `B / 001` moves but stays unchanged: the profile ignores `Note` and allows a price difference of 0.01. `A / 002` disappears and `A / 003` appears. Enable **Unchanged** to see all four rows.

Stop development with Control+C. Run `npm run tauri -- build --bundles app`, then open `target/release/bundle/macos/Roockrift.app` in Finder. Comparing files does not need a server or a network connection.

## Scope and limits

Use UTF-8 CSV (comma, semicolon or tab) or XLSX files, in any combination. Choose the header row and match on one or more columns. Blank or duplicate keys need review. RIFT compares stored formulas without recalculating them. It does not compare charts, styles or formatting, or edit source files. Linux and Windows are deferred and untested.

See [input limits and measurements](docs/benchmarks.md), [profile and report formats](docs/formats.md) and [release checks](docs/macos.md).

## Whole workbooks

Choose two `.xlsx` files and RIFT compares every sheet at once, with no setup. CSV files still go through Match rules.

- **Detected** panel: one line per sheet pair (for example `1_server Alpha ↔ 01_server Alpha`) with the header row, start column, key, duplicate mode, confidence (hover for reasons) and the profile used. Skipped sheets show why, and their header fields (such as Export Date) are still compared. Sheets found in only one file are listed.
- **Adjust** opens the sheet, header row, key and mapping screens for that pair. Compare then re-runs only that pair. **Duplicates** switches a pair between **Match occurrences** and **Sum by part** and re-runs only that pair.
- **Sheet tabs** sit above the grid, with a change count per sheet and a workbook total. Switch with ⌃Tab / ⌃⇧Tab or ⌥⌘→ / ⌥⌘←, or with the arrow keys on a focused tab. F8 / ⇧F8 continue into the next or previous sheet with changes.
- Each sheet shows its **Header fields** (metadata above the table) and a **Totals** strip with Before → After and the difference.
- **Profiles**: **Save as profile** keeps the active pair's detected settings. A saved profile whose key and columns fit a pair is applied automatically. Otherwise the built-in, read-only **Configurator / BoQ** preset applies when both sides have a `Product Number` or `Product #` column: occurrence mode, whitespace-normalised keys, and tables that end at Total or Disclaimer rows.
- Exports cover every sheet pair, the detection info, header fields, totals and skipped sheets. **Visible rows only** applies the current filter to every sheet.

## Inspect and export

- **Inspector**: select a cell and press Return, or double-click it. It shows the full raw values, the Before and After cell positions (for example `C2 → C4`) and why the cell differs. Values longer than 65,536 characters load in parts. **Copy** always copies the whole value.
- **Export** (⇧⌘E for JSON, or the toolbar buttons for JSON and Markdown): the default is the **Full report**, with every row. It ignores the current search and status filters. Choose **Visible rows only** to export just the filtered rows. The report records the filter, and its counts still cover the full run. JSON is the authoritative format. Markdown escapes cell text, so it can never become HTML or break a table.

## Settings and profiles

- **Settings** (⌘, or the Roockrift menu): theme (Match system, Light, Dark), high contrast, accent and status colors, font, size, row density, inspector position and split. Changes apply at once. Each section has its own reset.
- **Shortcuts**: focus a shortcut, press Return, then press the new keys. RIFT refuses duplicates and standard macOS keys (⌘C, ⌘V, ⌘X, ⌘A, ⌘Z, ⇧⌘Z, ⌘Q, ⌘W, ⌘H, ⌥⌘H, ⌘M, ⌃⌘F and Escape). The menu bar uses the same bindings.
- **Profiles**: on Match rules, name the rules and choose Save profile. Pick a saved profile to reuse it. Saving under the same name replaces it. Settings › Profiles exports, imports and deletes profiles as versioned JSON. RIFT rejects unknown profile versions. If a profile's key columns are missing from the chosen files, it shows the error and keeps Compare disabled.
- Preferences are stored in `~/Library/Application Support/dev.deroock.roockrift/preferences.json`. They contain no file paths, recent files or table contents. If the file is corrupted, RIFT renames it to `preferences.json.corrupt`, starts with defaults and tells you why.

![About window](docs/screenshots/about.png)

## License

[MIT](LICENSE). Copyright (c) 2026 deroock.

## Disclaimer

Roockrift is provided as is, without warranty of any kind. You use it at your own risk. The author is not responsible for decisions made from its output or for any loss of data. Product and company names mentioned in this project belong to their owners; RIFT is not affiliated with or endorsed by them.

