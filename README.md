# Open CFO

A local statement library for macOS, Windows and Linux. Import multiple bank and credit card PDFs,
review the suggested transactions, then explore monthly cash flow, spending
categories and the original statements in a desktop dashboard.

The [landing page](https://sritampatnaik.github.io/open-cfo/#download) offers
preview archives when published through the Pages workflow: Apple silicon
Mac (macOS 14+), Windows x64, and Linux x86_64 (built on Ubuntu 24.04).
These builds aren't publisher-signed or notarized. Your OS may block them.

## Run from source

Install current stable Rust and Cargo with [rustup](https://rustup.rs/) and Git.
To try an unmerged branch, add `--branch <branch-name>` after `git clone`.

```sh
git clone https://github.com/sritampatnaik/open-cfo.git
cd open-cfo
```

**Windows and Linux:** run the portable Rust desktop app. Windows needs the
MSVC toolchain with the Visual Studio C++ build tools and Windows SDK. Linux
needs a C compiler and linker (`build-essential` on Ubuntu), a Wayland or X11
desktop with OpenGL, and a working file chooser portal (`xdg-desktop-portal`
and the backend for your desktop). SQLite is bundled on both platforms.

```sh
cargo run --locked -p open-cfo-desktop
```

**macOS:** use macOS 14 or later with Xcode 15 or newer or the corresponding
Command Line Tools (`xcode-select --install`). Run `./scripts/run.sh` to build
the Rust library and launch the native SwiftUI app. You can also run the Cargo
command above on a Mac. Both clients share the same local ledger; use one at
a time, as neither watches for edits from another process.

The shared `core/` crate handles statement parsing, categories, validation,
duplicates, monthly totals and SQLite storage. The `desktop/` client uses
egui and a Rust PDF text extractor. The SwiftUI client calls the same core
through a C interface and uses PDFKit and Vision for document display and
on-device OCR. There is no sync service.

## Import and review

1. Press Ctrl+O (⌘O on Mac) to choose one or more unlocked PDFs. Each
   file can be up to 100 MB and 500 pages. The native Mac window also accepts drops.
2. Compare each file with the extracted rows (**View PDF** on native Mac).
   Fix the bank, account type, currency,
   period, signs and rows as needed. Negative amounts are outflows. Uncheck
   files to skip them. Nothing is saved until you click **Import**.
3. Select a month. PDFs are filed by the last day of their statement period.
   Transactions appear in their own calendar month, with a link back to the
   source even for cross-month statements. Each currency has separate totals.
   Transfers are visible but excluded from cash flow and category spending.
   Positive refunds count as inflows; spending shows gross outflows.
4. Use **Overview** to scan inflow, outflow, net cash flow and recent activity.
   Select a month on the chart to compare up to six imported months in one
   currency. Switch between the net trend and paired inflow/outflow bars.
   With only one month available, the chart shows bars.
   Click a spending category or use Ctrl+K (⌘K on Mac) to search the month's **Transactions**,
   including transfers. Change a category in the transaction list or Mac inspector.
5. Open **Statements** to edit or remove a statement. The portable app can
   export the saved PDF with **Save PDF as…**. Removing a statement does not
   change the original file. In the native Mac app, press ⌥⌘I to toggle
   the inspector or ⌘S to toggle the sidebar.

The portable client needs searchable PDFs for automatic extraction. For
image-only scans, enter rows manually or use the native Mac app's OCR. The parser
looks for date-led rows with a description and a two-decimal amount. Numeric
dates default to day-first except for recognized US formats. Unsigned values
may be inferred from running balances or descriptions. Bank layouts, wrapped
rows, foreign amounts and scans can produce wrong or missing transactions.
**Always reconcile against the PDF.** Exact copies are skipped; matching
postings in regenerated statements are flagged and unchecked by default.
Overlapping periods are not automatically reconciled.

## Storage and tests

Imported PDFs and transactions stay in one SQLite database:

- Windows: `%LOCALAPPDATA%\OpenCFO\ledger.sqlite`
- Linux: `$XDG_DATA_HOME/OpenCFO/ledger.sqlite` (default `~/.local/share/OpenCFO/ledger.sqlite`)
- macOS: `~/Library/Application Support/OpenCFO/ledger.sqlite` (existing libraries open without conversion)

The database is not separately encrypted; use disk encryption and check your backup settings.
Classification uses local merchant and description rules, with manual
corrections. The app makes no OpenAI or other network requests. It does not
require an API key.

```sh
cargo test --workspace --locked

# Additional macOS integration tests. Rebuild the static library before SwiftPM.
cargo build --locked -p open-cfo-core
swift test
```

For a native Mac release build, run `cargo build --release --locked -p open-cfo-core`
then `OPEN_CFO_RUST_PROFILE=release swift build -c release --product OpenCFO`.

Tests cover generated searchable PDFs, compatibility with the existing Mac ledger,
corrections, duplicates, cross-year statements, categories, currencies, cash
flow, and headless rendering of the portable workspace and editor. macOS also
tests the Swift bridge, PDFKit and detecting changes between review and import.

## Landing page

Run `python3 -m http.server 8000 --directory site` and visit <http://localhost:8000>.
The video and stills show the Mac app with a synthetic ledger. The site serves
Inter locally (OFL notice in [site/fonts](site/fonts)).
The [platform icons](site/icons.svg) are adapted from
[OpenBoard](https://github.com/igorsyrbu/openboard) under its [MIT license](site/OpenBoard-LICENSE.txt).

Download archives are generated, not committed. For a full local preview, copy
the three archives from the `download-*` workflow artifacts into `site/downloads/`
and run `python3 scripts/check-site.py`. This verifies the links and executables
and writes the checksum list. To make an archive locally, use the corresponding
release build above (for the portable app, `cargo build --release --locked -p open-cfo-desktop`),
then `python3 scripts/package.py <mac|windows|linux> <path-to-executable>`.
The result is in `target/downloads/`.

The **Publish landing page** workflow builds packages on each OS, assembles
`site/` with those downloads, and verifies the site. Pull requests test this
without deploying. To publish, select **GitHub Actions** under **Settings → Pages**
(branch publishing can serve the README instead), then run **Publish landing page**
manually from `main`. Re-run it to publish updated builds.

## License

[MIT](LICENSE)
