import OpenCFOStorage
import SwiftUI
import UniformTypeIdentifiers

@MainActor
struct WorkspaceView: View {
    @State private var library = Library()
    @State private var showsInspector = true
    @State private var choosing = false
    @State private var batch: Batch?
    @State private var targeted = false

    private struct Batch: Identifiable {
        let id = UUID()
        let urls: [URL]
    }

    var body: some View {
        NavigationSplitView {
            List(selection: Binding(get: { library.month }, set: { library.select($0) })) {
                Section("Months") {
                    if library.months.isEmpty { Text("No statements").foregroundStyle(.secondary) }
                    ForEach(library.months, id: \.self) { month in
                        Label(monthLabel(month), systemImage: "calendar").tag(month)
                    }
                }
            }
            .listStyle(.sidebar)
            .navigationSplitViewColumnWidth(min: 160, ideal: 210, max: 320)
            .safeAreaInset(edge: .bottom, alignment: .leading) {
                Label("On this Mac", systemImage: "lock").font(.callout).foregroundStyle(.secondary).padding()
            }
        } detail: {
            Group {
                if !library.ready {
                    ProgressView()
                } else if let month = library.month {
                    MonthView(library: library, month: month)
                        .id(month + library.currency)
                } else if library.statements.isEmpty {
                    ContentUnavailableView {
                        Label("Import your statements", systemImage: "doc.on.doc")
                    } description: {
                        Text("Drop bank or credit card PDFs here.\nReview the transactions before saving them on this Mac.")
                    } actions: {
                        Button("Choose PDFs…") { choosing = true }
                            .buttonStyle(.borderedProminent).controlSize(.large)
                    }
                } else {
                    ContentUnavailableView("Select a month", systemImage: "calendar")
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(.background)
            .inspector(isPresented: $showsInspector) {
                StatementInspector(library: library)
                    .inspectorColumnWidth(min: 210, ideal: 250, max: 360)
            }
            .toolbar {
                Button("Import PDFs", systemImage: "square.and.arrow.down") { choosing = true }
                    .keyboardShortcut("o").disabled(!library.ready).help("Import PDFs")
                Button {
                    showsInspector.toggle()
                } label: {
                    Label("Toggle Inspector", systemImage: "sidebar.right")
                }
                .help("Toggle Inspector")
                .keyboardShortcut("i", modifiers: [.command, .option])
            }
        }
        .task { await library.open() }
        .onChange(of: library.selected) { _, id in
            if id != nil { showsInspector = true }
        }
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
}
