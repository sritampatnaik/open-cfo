# Open CFO

A native macOS statement library. Import multiple bank and credit card PDFs,
review the suggested transactions, then explore monthly cash flow, spending
categories and the original statements in a workspace inspired by
[OpenBoard for Mac](https://github.com/igorsyrbu/openboard).

## Run on a Mac

Use macOS 14 or later with Xcode 15 or newer, or the corresponding Command Line
Tools (`xcode-select --install`). Swift 5.9 or later and the macOS SDK are required.
The SDK provides SQLite; there are no third-party Swift dependencies.
To try an unmerged branch, add `--branch <branch-name>` after `git clone`.

```sh
git clone https://github.com/sritampatnaik/open-cfo.git
cd open-cfo
./scripts/run.sh
```

The script runs `swift run OpenCFO` from the package root. To build without
launching, run `swift build --product OpenCFO`. Alternatively, open `Package.swift`
in Xcode, choose **OpenCFO** and **My Mac**, then press ⌘R.

## Import and review

1. Press ⌘O to choose one or more PDFs, or drop them into the window. Each
   file can be up to 100 MB and 500 pages. Use unlocked copies.
2. Check each file against **View PDF**. Fix the bank, account type, currency,
   period, signs and rows as needed. Negative amounts are outflows. Uncheck
   files to skip them. Nothing is saved until you click **Import**.
3. Select a month. PDFs are filed by the last day of their statement period.
   Transactions appear in their own calendar month, with a link back to the
   source even for cross-month statements. Each currency has separate totals.
   Transfers are visible but excluded from cash flow and category spending.
   Positive refunds count as inflows; spending shows gross outflows.
4. Use **Overview** to scan inflow, outflow and net cash flow. Click a
   category or use ⌘K to search the month's **Transactions**, including transfers.
   Select a card or row to inspect it and change its category.
5. Open **Statements** or toggle the inspector with ⌥⌘I to view, edit or
   remove a saved statement. Removing a statement does not change the original
   file. Drag the sidebar and inspector edges to resize them, or press ⌘S
   to toggle the sidebar.

Extraction uses PDFKit, with local Vision OCR for pages without text. It
looks for date-led rows with a description and a two-decimal amount. Numeric
dates default to day-first except for recognized US formats. Unsigned values
may be inferred from running balances or descriptions. Bank layouts, wrapped
rows, foreign amounts and scans can produce wrong or missing transactions.
**Always reconcile against the PDF.** Exact copies are skipped; matching
postings in regenerated statements are flagged and unchecked by default.
Overlapping periods are not automatically reconciled.

## Storage and tests

The app keeps imported PDFs and transaction data in
`~/Library/Application Support/OpenCFO/ledger.sqlite` on the Mac. The database
is not separately encrypted; use FileVault and check your backup settings.
Classification uses local merchant and description rules, with manual
corrections. The app makes no OpenAI or other network requests. It does not
require an API key.

```sh
swift test
```

Tests cover SQLite persistence, corrections, duplicates, cross-year statements,
categories, currency separation and cash flow. macOS also tests reading a
generated PDF and detecting changes between review and import. The storage
targets can run on Linux with Swift, `pkg-config` and SQLite development headers
(`libsqlite3-dev` on Ubuntu); a passing test there does not verify the Mac app.

## Landing page

Open `site/index.html` directly, or run `python3 -m http.server 8000 --directory site`
and visit <http://localhost:8000>. The window artwork is an illustration.

The GitHub Pages workflow is manual. Once the files are on `main`, a maintainer
can select **GitHub Actions** under **Settings → Pages** and run **Publish landing
page** from `main`. It uploads only `site/`. Pushing a branch does not publish it.

## License

[MIT](LICENSE)
