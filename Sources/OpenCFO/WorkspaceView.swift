import OpenCFOStorage
import SwiftUI
import UniformTypeIdentifiers

@MainActor
struct WorkspaceView: View {
    @Bindable var library: Library
    @AppStorage("sidebarWidth") private var sidebarWidth = 216.0
    @AppStorage("detailsWidth") private var detailsWidth = 288.0
    @State private var showsSidebar = true
    @FocusState private var searching: Bool
    @State private var choosing = false
    @State private var batch: Batch?
    @State private var targeted = false

    private struct Batch: Identifiable {
        let id = UUID()
        let urls: [URL]
        let snapshot: Library.ImportSnapshot
    }

    var body: some View {
        let summary = library.summary
        let categories = Set(summary.entries.map(\.category)).sorted { $0.rawValue < $1.rawValue }
        let rows = library.page == .transactions ? summary.entries.filter { row in
            (library.category == nil || row.category == library.category) &&
                (library.search.isEmpty || row.detail.localizedCaseInsensitiveContains(library.search)
                 || row.category.rawValue.localizedCaseInsensitiveContains(library.search))
        } : summary.entries
        GeometryReader { proxy in
            let inspector = library.showsInspector && library.page != .statements && library.page != .netWorth
            let left = min(sidebarWidth, inspector ? max(210, proxy.size.width - 665) : 320)
            let right = min(detailsWidth, max(225, proxy.size.width - (showsSidebar ? left : 0) - 410))
            HStack(spacing: 0) {
                if showsSidebar {
                    WorkspaceSidebar(library: library, categories: categories, focus: $searching, toggle: toggleSidebar)
                        .frame(width: left)
                        .overlay(alignment: .trailing) {
                            PanelGrip(width: $sidebarWidth, limits: 210...320).offset(x: 5)
                        }.zIndex(1)
                }
                VStack(spacing: 0) {
                    header(count: library.page == .statements ? library.sources.count : rows.count)
                    Color.rule.frame(height: 1)
                    content(summary: summary, rows: rows)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }.framedPage()
                if inspector {
                    StatementInspector(library: library)
                        .frame(width: right)
                        .framedPage()
                        .overlay(alignment: .leading) {
                            PanelGrip(width: $detailsWidth, limits: 225...380, trailing: true)
                        }
                }
            }
        }
        .background(Color.sidebar)
        .foregroundStyle(Color.ink)
        .tint(Color.action)
        .ignoresSafeArea()
        .background {
            Group {
                Button("Toggle sidebar", action: toggleSidebar).keyboardShortcut("s")
                Button("Search transactions") {
                    showsSidebar = true
                    Task { @MainActor in
                        await Task.yield()
                        searching = true
                    }
                }.keyboardShortcut("k")
            }.frame(width: 0, height: 0).opacity(0).accessibilityHidden(true)
        }
        .task { await library.open() }
        .overlay {
            if targeted {
                RoundedRectangle(cornerRadius: 10).strokeBorder(.tint, lineWidth: 3)
                    .padding(5).allowsHitTesting(false)
            }
        }
        .dropDestination(for: URL.self) { urls, _ in
            // Net Worth has dedicated local-only PDF flows. Never route a drop
            // there to the bank statement importer, which may have AI enabled.
            guard library.page != .netWorth, library.ready, let snapshot = library.importSnapshot,
                  batch == nil, !urls.isEmpty,
                  urls.allSatisfy({ $0.isFileURL && $0.pathExtension.lowercased() == "pdf" })
            else { return false }
            batch = Batch(urls: urls, snapshot: snapshot)
            return true
        } isTargeted: { targeted = $0 && library.page != .netWorth }
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.pdf], allowsMultipleSelection: true) {
            switch $0 {
            case .success(let urls):
                if !urls.isEmpty, let snapshot = library.importSnapshot { batch = Batch(urls: urls, snapshot: snapshot) }
            case .failure(let error): library.error = error.localizedDescription
            }
        }
        .sheet(item: $batch) { ImportSheet(library: library, urls: $0.urls, snapshot: $0.snapshot) }
        .alert("Open CFO", isPresented: Binding(get: { library.error != nil }, set: { _ in library.error = nil })) {
            if !library.ready { Button("Retry") { Task { await library.open() } } }
            Button("OK") {}
        } message: { Text(library.error ?? "") }
    }

    private func toggleSidebar() {
        withAnimation(.snappy(duration: 0.25)) { showsSidebar.toggle() }
    }

    private func header(count: Int) -> some View {
        HStack(spacing: 12) {
            if !showsSidebar {
                Button("Show sidebar", systemImage: "sidebar.left", action: toggleSidebar)
                    .labelStyle(.iconOnly).buttonStyle(.plain).padding(.leading, 64)
            }
            VStack(alignment: .leading, spacing: 3) {
                if library.page == .netWorth {
                    Text("Net Worth").font(.system(size: 27)).tracking(-0.65)
                } else if let month = library.month {
                    HStack(spacing: 6) {
                        Text(library.page.rawValue).font(.system(size: 12)).foregroundStyle(Color.muted)
                        CountBadge(count: count, tint: .muted)
                    }
                    Text(monthLabel(month)).font(.system(size: 27)).tracking(-0.65)
                } else {
                    Text("Welcome").font(.system(size: 27))
                }
            }.lineLimit(1).minimumScaleFactor(0.65)
            Spacer(minLength: 0)
            if library.page == .netWorth {
                Label("Current balances", systemImage: "clock").foregroundStyle(Color.muted)
            } else if library.currencies.count > 1 {
                Picker("Currency", selection: $library.currency) {
                    ForEach(library.currencies, id: \.self) { Text($0) }
                }.labelsHidden().fixedSize().onChange(of: library.currency) { _, _ in
                    library.navigate(library.page)
                }
            } else {
                Text(library.currency).font(.callout.weight(.medium)).foregroundStyle(.secondary)
            }
            if library.page != .netWorth {
                Button("Import PDFs", systemImage: "plus") { choosing = true }
                    .buttonStyle(CapsuleAction(prominent: true)).keyboardShortcut("o").disabled(!library.ready)
            }
            if library.page != .statements && library.page != .netWorth {
                Button {
                    if library.showsInspector { library.closeInspector() } else { library.showsInspector = true }
                } label: { Image(systemName: "sidebar.right") }
                    .buttonStyle(CapsuleAction(iconOnly: true)).help("Toggle inspector (⌥⌘I)")
                    .keyboardShortcut("i", modifiers: [.command, .option])
            }
        }
        .padding(.horizontal, 28).frame(height: 84).background(WindowDragRegion())
    }

    @ViewBuilder private func content(summary: MonthSummary, rows: [Entry]) -> some View {
        if !library.ready {
            ProgressView()
        } else if library.page == .netWorth {
            NetWorthView(library: library)
        } else if library.statements.isEmpty {
            VStack(spacing: 16) {
                LedgerMark().frame(width: 52, height: 52)
                Text("Your first month").font(.system(size: 32))
                Text("Drop bank or credit card PDFs here, confirm the month and currency, then review transactions before saving on this Mac.")
                    .foregroundStyle(.secondary).multilineTextAlignment(.center).frame(maxWidth: 312)
                Button("Choose PDFs…") { choosing = true }.buttonStyle(CapsuleAction(prominent: true))
                Label("No account or bank login needed", systemImage: "lock")
                    .font(.callout).foregroundStyle(.secondary)
            }.padding(24)
        } else if library.page == .statements {
            StatementInspector(library: library)
        } else {
            MonthView(library: library, summary: summary, rows: rows)
                .id((library.month ?? "") + library.currency)
        }
    }
}
