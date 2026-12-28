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

## Net Worth

Open **Net Worth** even if you haven't imported a statement. This is a current
snapshot, independent of monthly transaction flows. Add savings accounts and
debts as positive balances. Add stocks by ticker, share count (including
fractional shares), currency and current price per share. Edit a holding to
change it or remove it. Combine multiple lots of the same ticker and currency.

The estimate adds stock values, savings, included brokerage balances and CPF, then subtracts debt. Select the
reporting currency (initially SGD). For each other currency, choose **Set rate**
and enter the value of one foreign unit in the reporting currency. Changing
the reporting currency clears those rates. Prices and rates are snapshots,
not live feeds. Items without a price or exchange rate are excluded and the
result is labeled **Partial total**. Updating a balance never creates a
transaction. Don't count a brokerage balance and the same shares twice.

Manual entries work offline. For optional US stock prices, use **US prices**
on macOS or **Finnhub quotes** on Windows/Linux to save your own
[Finnhub key](https://finnhub.io/register) in macOS Keychain, Windows
Credential Manager or Linux Secret Service. Use **Refresh** on an individual
US stock denominated in USD. Only the ticker and authentication key go to
[Finnhub](https://finnhub.io/docs/api/quote), not quantities, balances or PDFs.
Quotes can be delayed; check the displayed timestamp. A failed lookup retains
the saved price. The free plan is for [personal use](https://finnhub.io/pricing).
Remove the key in the same panel before uninstalling to clear the local credential.

### Endowus monthly statements

1. In Endowus, open your profile → **View account info → Monthly statements**
   and [download the Singapore statement](https://help.endowus.com/hc/en-sg/articles/50801165492761-Where-can-I-see-my-monthly-statements-SG).
2. In Open CFO, go to **Settings → Brokerages → Endowus → Upload PDF**.
   Check the month, investment names, funding sources (Cash, CPF, SRS or Other)
   and SGD closing values. Correct or add rows as needed. Exclude totals,
   duplicate investments and anything already counted elsewhere.
3. Save the reviewed report. **History** tracks uploaded and missing months
   from your first saved statement. The previous month is due after the first
   two weeks of the new month (Singapore time). This is a reminder, not a
   live check of your Endowus account.

Only the newest month's included balances count under **Net Worth → Brokerages**.
Uploading a missing older month won't change the total. Replacing a month
replaces its PDF and balances. Removing the newest month brings the previous
one back into the total.

### CPF balances

In **Net Worth → Add CPF**, choose the month and enter the uninvested
**Ordinary**, **Special** and **MediSave** balances in SGD (0 for an empty account).
Or choose **Autofill from PDF** with an account balances PDF from
[CPF My statements](https://www.cpf.gov.sg/member/ds/statements).
Verify all three amounts. Don't include money already counted in a CPF-funded
Endowus holding. **Edit** lets you replace or remove the current CPF snapshot;
there is no monthly CPF history.

Use these dedicated actions, not the bank statement importer. They process
reports on device even when OpenAI is enabled, keep the reviewed PDF locally,
and never create transactions. Use unlocked PDFs with selectable text (the
native Mac app can also read scans). Extraction suggests values from recognizable
labels and tables; unfamiliar layouts or other currencies can produce missing
or incorrect suggestions. Check the original before saving.

### Connect Saxo

In **Settings → Brokerages**, choose **Connect** next to Saxo. The optional
connection is for a personal, funded account held directly with Saxo. Each user
needs their own [Saxo application](https://www.developer.saxo/openapi/appmanagement#/).
Open CFO does not have a shared application key or a trading interface.

1. [Create a Saxo developer account](https://www.developer.saxo/accounts/sim/signup).
   Sign in to the developer portal, then create and test a SIM app.
2. [Request a LIVE app](https://www.developer.saxo/openapi/appmanagement#/).
   In **Live Apps**, link your funded account and choose **Request LIVE app**.
   Leave trading **disabled**.
3. Choose [Authorization Code Grant (PKCE)](https://www.developer.saxo/openapi/learn/oauth-authorization-code-grant-pkce),
   not plain Code. Copy `http://127.0.0.1/opencfo/callback` from Open CFO and
   register it as the redirect URL **without a port**. Open CFO listens only
   on loopback, on a temporary port during sign-in.

[Full Saxo setup instructions](https://www.developer.saxo/openapi/learn/direct-clients-request-for-openapi-application-credentials-for-the-live-environ)

Enter only the **LIVE App Key** in Settings. Never paste a secret, password
or access token. Sign in on Saxo’s website in your browser, then return to Open CFO.

Check **Net Worth**. The snapshot shows the combined value of all your Saxo
accounts, cash by currency, positions, quantities and available trading P&L.
Cash and positions are details of Saxo’s total, not extra assets. With
existing manual entries the snapshot starts excluded. Check for overlaps
before enabling **Include in Net Worth**. Set a rate if Saxo’s reporting
currency differs from yours.

Use **Refresh** in Brokerages for a new snapshot. Open CFO only requests portfolio
data on connect or refresh. A failed request keeps the last snapshot. If Saxo
expires the session, **Reconnect** and leave the key blank to reuse it. Market
data may be delayed. Connecting and refreshing never send the snapshot to
OpenAI or Finnhub. See [Ask CFO](#ask-cfo) for optional chat analysis of
net worth totals.

The OS credential store holds the App Key and refresh credentials; SQLite stores
the latest snapshot, not the tokens. **Disconnect** removes both local copies.
Revoke access separately at Saxo. Each provider has its own credential and
snapshot. To add another broker, register its setup metadata and read-only
session and portfolio adapters in `core/src/broker.rs`; both desktops use that list.

For a local simulation test from source, set `SAXO_SIM_APP_KEY` to the **SIM**
App Key and run `cargo test --locked -p open-cfo-core saxo_simulation -- --ignored`.
This opens Saxo’s simulation sign-in and verifies reads and token refresh without
writing simulated balances or credentials to the ledger or keyring.

## Import and review

1. From Overview, Transactions or Statements, press Ctrl+O (⌘O on Mac)
   to choose one or more unlocked bank or credit card PDFs. Each
   file can be up to 100 MB and 500 pages. The native Mac window also accepts drops.
2. Check the suggested **month and currency** for each PDF. Open CFO looks at
   the first page for the closing month and can fall back to the filename
   locally. Choose a month for unknowns or uncheck files to skip them.
   Currency detection runs on your device. If the header is missing or
   ambiguous, the dropdown defaults to **SGD**. You can change the currency
   before Next or in review. This changes the currency label, not the amounts.
3. Click **Next** to extract transactions from the selected files. Review opens
   on **Transactions**. Compare each draft with the original (**View PDF** on
   native Mac). Check the bank, account type, currency and filing month in
   **Statement details**. Select **Inflow**, **Outflow** or **Transfers** to
   inspect those rows, then **All** to see everything.
   The totals cover the entire selected PDF, even across months, and update
   as you edit amounts or categories. Negative amounts are outflows.
   Filtering doesn’t change what gets imported. Nothing is saved until you
   click **Import**. PDFs are filed under your selected month.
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

## Ask CFO

Choose **Ask CFO** in the toolbar (⌘J on Mac) or the Windows/Linux sidebar.
The panel on the right starts with your selected month and currency. It uses
transaction dates, not statement filing months, and ignores filters in the
Transactions view. Net worth is the current snapshot, not a historical total.
The progress label follows actual operations, like searching statements or
calculating totals. Expand **steps** on an answer to review what ran.

- Ask “Where did my money go?”, “Compare with last month”, “What were my
  biggest expenses?” or “What’s my net worth?”.
- “How much did I spend on Grab this whole year?” uses January 1 through
  today on your device, regardless of the selected month. You can also ask
  about “last year”, “in 2025” or “the last 90 days” (1–366 days, including
  today). These totals run locally even with OpenAI or Ollama selected.
  They cover saved accounts in the selected currency. Spending counts
  charges, excluding transfers and positive refunds. The breakdown shows
  only months with imported activity; missing months are unknown, not zero.
  Ask about one month to preview edits.
- Combine filters: “Spending on Grab over $10 from 2026-01-10 to 2026-03-15
  by bank”, “Income from DBS by month in Q1 2026” or “Compare spending
  by category in January 2026 vs December 2025”. Dates are inclusive.
  “Last 3 months” starts on the first of the month two months before today.
  Comparisons subtract the second period from the first, and flag missing
  activity instead of assuming a zero. Only imported transactions count.
- Group by month, category, bank, or merchant (the full saved description,
  ignoring case). Use `bank "My Bank"` for a custom bank name. Thresholds
  like “over $10” or “at least 10.50” apply to individual transaction
  magnitudes in the selected currency. Group details and transaction lists
  show up to 24 rows per period; totals include **all** matches.
- Try “How much did I spend on Grab this year?” → “Break it down by
  category” → “Only dining” → “Show those transactions”. To revisit an
  earlier query after changing topics, ask “Go back to Grab”. Ask CFO
  remembers up to eight distinct filters in memory and recalculates from
  local data. It doesn't attach filter history or the transcript to prompts.
  Grouped, concept-based and range queries are read-only.
- Try “How much did I spend on GRAB?” then “Move those to Travel”. Description
  matching ignores case and includes substrings such as GRABFOOD. Review the
  exact rows and their old and new categories, then **Apply** or **Cancel**.
  You can change up to 50 matching transactions at once. If a reviewed row
  changes, ask again for a fresh preview.
- “Always categorize GRAB as Transport” proposes a new rule at the end of
  **AI Settings** for future imports. It does not edit saved transactions.
  Chat cannot delete data, change amounts, place trades or move money.

- “Check for duplicate charges” groups matching dates, descriptions and
  amounts. “Show unusual expenses” flags charges at least three times the
  median of five or more matching expenses. These are hints, not proof of
  errors. Neither check edits the ledger.
- “Show my holdings” lists included investments and CPF balances.
- “Search statements for annual fee” ranks excerpts from bank and card PDFs
  covering the month and currency, alongside matching saved transactions.
  Check the source labels: an original PDF can include other dates and may
  differ from corrected entries. Search uses the PDF text layer, not OCR;
  saved transactions remain searchable for scans.

**Settings → AI Settings → Ask CFO** lets you choose chat separately from
imports. Save your choice. The transcript stays in memory; **Clear** discards
it. Changing month or currency starts a fresh conversation.

| Chat choice | What it uses |
| --- | --- |
| Built-in (default) | Common questions and commands, entirely offline. No model required. |
| Ollama | A local tool-capable model such as `qwen3:4b`. It can read matching tool results, including transaction details, holdings and relevant PDF excerpts, to explain them on this device. |
| OpenAI | Your new question and fixed tool definitions. By default, OpenAI selects the tools in one request and the app displays their local results without sending them back. |
| OpenAI with **Share calculated financial summaries** enabled | Allows follow-up model requests with months, currencies, counts, totals, category breakdowns and net worth balances. These summaries don't contain merchant names, transaction rows, individual positions, PDF excerpts or chat history. Even an aggregate can reveal a single charge. |

Don't include private details in an OpenAI question. OpenAI chat uses the
Responses API with `store: false`; normal API charges and retention policies
apply. The OpenAI key also enables any saved OpenAI import tasks. To keep
imports offline, choose local models or built-in tasks before enabling the key.

With a tool-capable model, try “Compare spending, check for duplicates and
flag unusual charges.” The model can combine up to six native Rust tool calls.
If the built-in parser recognizes the dates and filters but not the phrasing,
the selected model can request a read-only `query`. Rust validates literal
filter values against the question and keeps locally resolved constraints.
Flexible reports aren't sent back to OpenAI, even with sharing enabled.
Ollama and opted-in OpenAI analysis can use up to four model requests per
question. Check generated explanations against the local results shown below
them. Ask separately for an edit: only the initial request can propose one,
and no model can approve it.

Chat model requests share a 60-second network timeout per question. If the
first request fails, Ask CFO can show a labeled Built-in result for a simple
question like “How much did I spend on Grab?”. It never retries an edit or
switches to a different model provider. If later requests fail, you still
get the completed local results.

Statement retrieval combines sparse TF-IDF word vectors with a built-in
finance vocabulary on this device. Try “Search statements for ride sharing”
to find related descriptions such as Grab and Gojek, or “Spending on ride
sharing by merchant this year” to review which descriptions counted.
Concept matches are estimates based on known terms, not a general-purpose
embedding model. No cloud embedding service or MCP server is needed.
Search favors exact phrases and returns
up to five matches, with a partial-results notice at the 12-statement or
8,000-passage limit. The temporary index is discarded after the search.
Use transaction queries, not text search, for exact totals.

### AI settings and category rules

Imports run offline by default. Open **Settings → AI Settings** (⌘, on Mac)
to choose a provider and a model for **Statement month**, **Transaction
extraction**, **Categorization** and **Chat**. Choose **Built-in** for any task to
run it without an LLM. Save to apply your choices to future imports; the
app remembers each provider's models separately.

Under **Category context** (**Categorization rules** on Windows/Linux), click
**Add rule**, enter part of a description, and select a category. For example,
put `GRABFOOD → Dining` above `GRAB → Transport`. The first match wins,
ignoring case. Reorder with the arrows. You can save up to 50 rules of 1–80
characters each. Only rules that win a match in the current batch are added
to the categorization system prompt. Avoid sensitive text. Rules also override
the model or built-in suggestion locally, even when AI is off or unavailable.
You can still edit the result. Saved transactions aren't reprocessed.

**Ollama** uses a running local installation at `127.0.0.1:11434`. Install
the models you want in Ollama first (the defaults use `qwen3:4b` and
`qwen3:8b`). Choose a preset or enter an installed model name using the
pencil on Mac or the text field on Windows/Linux. Open CFO checks for local
GGUF model metadata before sending input. It won't download a model, use
an Ollama cloud model or fall back to OpenAI. If a model is unavailable,
review the built-in result.

#### Optional automatic OpenAI imports

With **OpenAI** selected and saved, choose **Add API key** (**OpenAI key**
on Windows/Linux), enter your own [API key](https://platform.openai.com/api-keys)
and click **Save & enable** once. The key is stored in macOS Keychain, Windows
Credential Manager or an unlocked Linux Secret Service keyring, not in SQLite.
Saving checks the key's format; the first eligible import or chat checks API access.
API usage is billed to your OpenAI account.

With the default OpenAI models enabled, selecting or dropping PDFs starts a short
month-only pass. When there are first-page date candidates, GPT‑6 Luna chooses among
them via Decisions. This request contains only normalized months (`YYYY-MM`)
and fixed labels such as `period` or `closing`. It includes no original
header text, filenames or transactions. If the model is unavailable or
uncertain, the app falls back to local detection or asks you to choose.
**Next** starts transaction processing for the files you kept.
Choose **Pause** before selecting files you want to keep entirely offline.
**Resume** reuses your saved key. **Remove key** disables OpenAI processing
and deletes the local credential without revoking it at OpenAI. Changes apply
to future imports; canceling cannot recall a request already sent. Existing
statements aren't reprocessed.

After **Next**, Open CFO constructs a short header and selects candidate lines from locally
extracted text. It filters common personal fields and masks patterns such as
long numbers and email addresses. **Masking can miss personal details.**
The Rust core sends this text (potentially including banks, balances,
merchants, dates and amounts) directly to the OpenAI Responses API over HTTPS
for extraction with GPT‑6.2 Sol (`store: false`). The [OpenAI Decisions API](https://developers.openai.com/api/docs/guides/decisions)
then receives verified description snippets in batches of up to 100 and matching rules.
GPT‑6 Luna selects from the app's categories. **Other** includes
refusals and choices below 0.75 confidence, a review heuristic, not an
accuracy guarantee. Other model choices use structured Responses (`store: false`)
instead of Decisions. With built-in extraction and AI categorization, only
descriptions present in the masked text are eligible for classification.
Confirm that transfers really are internal before saving.
The app never attaches the PDF, filename, local IDs or other statements.
Decisions uses no prompt cache breakpoints and has no `store` parameter.
[OpenAI's API data retention policies](https://developers.openai.com/api/docs/guides/your-data)
still apply. If secure storage or the API is unavailable, the text is empty or
over 100 KB, or OpenAI returns fewer rows than the local parser, the app keeps
the local draft with an explanation. Check the results before saving the batch.

## Storage and tests

Imported PDFs, transactions, AI preferences, category rules and Net Worth balances stay in one SQLite database:

- Windows: `%LOCALAPPDATA%\OpenCFO\ledger.sqlite`
- Linux: `$XDG_DATA_HOME/OpenCFO/ledger.sqlite` (default `~/.local/share/OpenCFO/ledger.sqlite`)
- macOS: `~/Library/Application Support/OpenCFO/ledger.sqlite` (existing libraries open without conversion)

The database is not separately encrypted; use disk encryption and check your backup settings.
OpenAI imports and Finnhub quotes are separate, optional services. Enabling
automatic imports does not enable stock lookups or send your Net Worth data.

Deleting the app doesn't remove the database or saved credentials. Before
uninstalling, disconnect brokers in **Settings → Brokerages**, remove the OpenAI key in **Settings → AI Settings** and the Finnhub key in
**Net Worth → US prices** (**Finnhub quotes** on Windows/Linux). Then quit the
app and remove the OpenCFO data directory above, including SQLite sidecar files.

Automated tests use synthetic responses and don't require a real API key.

```sh
cargo test --workspace --locked

# Optional: exercise an unlocked OS credential store with an isolated synthetic key.
cargo test --locked -p open-cfo-core os_credential_round_trip_and_restart -- --ignored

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
The tour and demo show the Mac app with synthetic statements and portfolio
balances. When the app changes, capture Overview, Import, Transactions, Statements,
Net Worth, Settings and Brokerages from the same build. Keep key fields empty. Replace
the lossless WebP screenshots and `workspace.mp4` together, update captions
and alt text in `site/index.html`, and bump cache versions for reused URLs.
The site serves
Inter locally (OFL notice in [site/fonts](site/fonts)).
The [platform icons](site/icons.svg) are adapted from
[OpenBoard](https://github.com/igorsyrbu/openboard) under its [MIT license](site/OpenBoard-LICENSE.txt).

Download archives are generated, not committed. For a full local preview, copy
the three archives from the `download-*` workflow artifacts into `site/downloads/`
and run `python3 scripts/check-site.py`. This verifies the tour controls, links and executables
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

The [brokerage marks](core/assets/README.md) belong to their respective owners.
