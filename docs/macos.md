# Build and verify on Apple Silicon

Install Xcode Command Line Tools (`xcode-select --install` if missing), native Node.js LTS with npm, and stable Rust via rustup. Use a native terminal. From the repository root:

```sh
sw_vers
uname -m
xcode-select -p
node -p 'process.arch'
node --version
npm --version
rustc -vV
cargo --version
rustup component add rustfmt clippy
```

Expect `arm64` for the shell and Node, and `aarch64-apple-darwin` for the Rust host. If not, leave Rosetta and install native toolchains. Do not set a global Cargo target override. See [README](../README.md) for tested versions.

## Local gate

Run these commands in order. Stop on the first failure. No GitHub account or Apple distribution credentials needed. The first install and build may download dependencies.

```sh
npm ci
npm run check
npm run test -- --run
npm run build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
npm run tauri -- build --bundles app
file target/release/bundle/macos/Roockrift.app/Contents/MacOS/roockrift
```

Look for `Mach-O 64-bit executable arm64`. If the path differs, use the path Tauri printed. The [single macOS job](../.github/workflows/ci.yml) checks the same build, not interactive behavior or speed. This is a local build, not a signed and notarized distribution.

## Interactive checklist

Use a test account and copies of synthetic fixtures. Save reports to a new folder, never over an input. Record build, macOS version, result and app-only screenshots for each run.

1. Run `npm run tauri -- dev`, check the RIFT title, **See what changed.** and **Try example**. Quit and stop Vite with Control+C. `lsof -nP -iTCP:1420 -sTCP:LISTEN` should print nothing. If busy, stop your own development session before retrying.
2. Disconnect networking. In Finder press ⇧⌘G, enter the absolute path to `target/release/bundle/macos/` and double-click **Roockrift.app**. Repeat step 1's UI checks. Monitor the app and its WebKit helpers for network attempts during use; a socket snapshot alone is insufficient.
3. Expect one modified, one unchanged, one removed and one added. Enable Unchanged; inspect `A / 001` quantity (`C2` = 2, `C4` = 3). Search with ⌘F, then export with ⇧⌘E. Check that full JSON still contains four rows in [reference order](../fixtures/example/expected.json). Open Markdown and test visible-only export separately.
4. Drop two files from Finder. Repeat with Open and Save dialogs, including Cancel, spaces, Unicode and a read-only input. Check source hashes with `shasum -a 256` before and after. Check bad files, identical files, headers only and no search matches separately.
5. Check Tab focus, arrows, copy/paste, ⌘, for settings, light/dark and high contrast, pane resizing, Retina text, full screen and trackpad scrolling. Open **Roockrift › About Roockrift** by keyboard. Check version and expansion, then close and verify focus returns.
6. Close the window, reopen from the Dock, change a test preference, quit with ⌘Q and relaunch. Check persistence without restoring documents. Cancel a [large comparison](benchmarks.md) during parsing and immediately run the example. No late results should replace it. Restore the test preference and reconnect when done.

## App icon

`src-tauri/icons/source.svg` is the master. Regenerate with `npx tauri icon src-tauri/icons/source.svg -o <temp dir>` and copy only the files already in `src-tauri/icons/`. The bundle ships a static `icon.icns`, which is the only icon macOS 13 to 15 use. macOS 26 Clear and Tinted styles need an Icon Composer `.icon` compiled by `actool` from full Xcode; without it, macOS 26 applies its own treatment to the static icon. Check Finder and Dock in Default, Clear Light and Clear Dark (System Settings › Appearance › Icon & widget style) after each icon change.

## Contributing

Keep `rift-core` independent of Tauri. Put macOS behavior in the shell. Include a synthetic regression fixture or test for each behavior change. Keep both lockfiles; update them only for intentional dependency changes. Run the gate and record which interactive checks you ran. Never submit real documents, private paths, reports or unredacted screenshots.
