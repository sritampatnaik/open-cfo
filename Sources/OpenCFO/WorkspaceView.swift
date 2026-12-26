import OpenCFOStorage
import SwiftUI
import UniformTypeIdentifiers

@MainActor
struct WorkspaceView: View {
    @State private var library = Library()
    @AppStorage("sidebarWidth") private var sidebarWidth = 250.0
    @AppStorage("detailsWidth") private var detailsWidth = 288.0
    @State private var showsSidebar = true
    @FocusState private var searching: Bool
    @State private var choosing = false
    @State private var batch: Batch?
    @State private var targeted = false

    private struct Batch: Identifiable {
        let id = UUID()
        let urls: [URL]
    }

    var body: some View {
        let summary = MonthSummary(library.statements, month: library.month ?? "", currency: library.currency)
        let categories = Set(summary.entries.map(\.category)).sorted { $0.rawValue < $1.rawValue }
        let rows = library.page == .transactions ? summary.entries.filter { row in
            (library.category == nil || row.category == library.category) &&
                (library.search.isEmpty || row.detail.localizedCaseInsensitiveContains(library.search)
                 || row.category.rawValue.localizedCaseInsensitiveContains(library.search))
        } : summary.entries
        GeometryReader { proxy in
            let inspector = library.showsInspector && library.page != .statements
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
                    Divider()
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
        .background(WorkspaceTint())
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
            guard library.ready, batch == nil, !urls.isEmpty,
                  urls.allSatisfy({ $0.isFileURL && $0.pathExtension.lowercased() == "pdf" })
            else { return false }
            batch = Batch(urls: urls)
            return true
        } isTargeted: { targeted = $0 }
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.pdf], allowsMultipleSelection: true) {
            switch $0 {
            case .success(let urls): if !urls.isEmpty { batch = Batch(urls: urls) }
            case .failure(let error): library.error = error.localizedDescription
            }
        }
        .sheet(item: $batch) { ImportSheet(library: library, urls: $0.urls) }
        .alert("Open CFO", isPresented: Binding(get: { library.error != nil }, set: { _ in library.error = nil })) {
            if !library.ready { Button("Retry") { Task { await library.open() } } }
            Button("OK") {}
        } message: { Text(library.error ?? "") }
    }

    private func toggleSidebar() {
        withAnimation(.snappy(duration: 0.25)) { showsSidebar.toggle() }
    }

    private func header(count: Int) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                if !showsSidebar {
                    Button("Show sidebar", systemImage: "sidebar.left", action: toggleSidebar)
                        .labelStyle(.iconOnly).buttonStyle(.plain).padding(.leading, 72)
                }
                Image(systemName: "chart.bar.fill").font(.system(size: 13, weight: .medium))
                    .foregroundStyle(.white).frame(width: 24, height: 24)
                    .background(.blue.gradient, in: RoundedRectangle(cornerRadius: 6))
                Text("Open CFO").font(.title3.weight(.semibold)).fixedSize()
                if let month = library.month {
                    Image(systemName: "chevron.right").font(.caption.bold()).foregroundStyle(.tertiary)
                    Label(monthLabel(month), systemImage: "calendar").lineLimit(1).foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
                if library.page != .statements {
                    Button {
                        if library.showsInspector { library.closeInspector() } else { library.showsInspector = true }
                    } label: {
                        Image(systemName: "sidebar.right")
                    }
                    .buttonStyle(CapsuleAction(iconOnly: true)).help("Toggle inspector (⌥⌘I)")
                    .keyboardShortcut("i", modifiers: [.command, .option])
                }
            }
            .padding(.horizontal, 20).frame(height: 48).background(WindowDragRegion())
            Divider()
            HStack(spacing: 10) {
                Label(library.page.rawValue, systemImage: library.page.symbol).font(.headline).lineLimit(1)
                CountBadge(count: count, tint: .blue)
                Spacer(minLength: 0)
                if library.currencies.count > 1 {
                    Picker("Currency", selection: $library.currency) {
                        ForEach(library.currencies, id: \.self) { Text($0) }
                    }.labelsHidden().fixedSize().onChange(of: library.currency) { _, _ in
                        library.navigate(library.page)
                    }
                } else {
                    Text(library.currency).font(.callout.weight(.medium)).foregroundStyle(.secondary)
                }
                Button("Import PDFs…") { choosing = true }
                    .buttonStyle(CapsuleAction()).keyboardShortcut("o").disabled(!library.ready)
            }
            .padding(.horizontal, 20).frame(height: 48)
        }
    }

    @ViewBuilder private func content(summary: MonthSummary, rows: [Entry]) -> some View {
        if !library.ready {
            ProgressView()
        } else if library.statements.isEmpty {
            ContentUnavailableView {
                Label("Import your statements", systemImage: "doc.on.doc")
            } description: {
                Text("Drop bank or credit card PDFs here.\nReview the transactions before saving them on this Mac.")
            } actions: {
                Button("Choose PDFs…") { choosing = true }.buttonStyle(CapsuleAction())
            }
        } else if library.page == .statements {
            StatementInspector(library: library)
        } else {
            MonthView(library: library, summary: summary, rows: rows)
                .id((library.month ?? "") + library.currency)
        }
    }
}
