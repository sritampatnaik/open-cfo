# Open CFO

An early native macOS app scaffold. The SwiftUI and AppKit shell opens a single
OpenBoard-inspired window with a sidebar, empty workspace and inspector. There
are no finance features, sample records or packaged downloads.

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

To check the shell, resize the panes, toggle the sidebar with its toolbar button
and toggle the inspector with ⌥⌘I. Closing the window quits the app.

## Storage and tests

`Sources/OpenCFOStorage` is a standalone Swift library that uses the system
SQLite C API through `Sources/CSQLite`. It opens in memory by default or at an
explicit file path. It accepts fixed SQL statements only. The shell does not
open a database or install a schema.

```sh
swift test
```

The tests cover in-memory isolation, reopening a temporary database and handling
SQL and open errors. They also run on Linux with Swift, `pkg-config` and SQLite
development headers (`libsqlite3-dev` on Ubuntu). Only the storage targets are
available on Linux; a passing test there does not verify the Mac app.

## Landing page

Open `site/index.html` directly, or run `python3 -m http.server 8000 --directory site`
and visit <http://localhost:8000>. The window artwork is an illustration.

The GitHub Pages workflow is manual. Once the files are on `main`, a maintainer
can select **GitHub Actions** under **Settings → Pages** and run **Publish landing
page** from `main`. It uploads only `site/`. Pushing a branch does not publish it.

## License

[MIT](LICENSE)
