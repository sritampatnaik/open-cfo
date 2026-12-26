import OpenCFOStorage
import SwiftUI

private struct Draft: Identifiable {
    let id = UUID()
    let url: URL
    var statement: Statement?
    var preview = ""
    var warnings: [String] = []
    var error: String?
    var included = true
    var saved = false

    var pending: Bool { included && !saved && statement != nil }
    var status: String {
        if saved { return "Imported" }
        if let error { return error }
        guard let statement else { return "Waiting…" }
        if statement.validationError != nil { return "Needs details" }
        let count = statement.entries.count
        return "\(statement.bank) · \(monthLabel(statement.month)) · \(count) \(count == 1 ? "row" : "rows")"
    }
}

struct ImportSheet: View {
    let library: Library
    @Environment(\.dismiss) private var dismiss
    @State private var drafts: [Draft]
    @State private var selection: UUID?
    @State private var processed = 0
    @State private var saving = false
    @State private var reader = PDFReader()
    @State private var apiKey = ""
    @State private var aiReview: Draft?

    init(library: Library, urls: [URL]) {
        self.library = library
        let items = urls.map { Draft(url: $0) }
        _drafts = State(initialValue: items)
        _selection = State(initialValue: items.first?.id)
    }

    var body: some View {
        let pending = drafts.filter(\.pending)
        VStack(spacing: 0) {
            HStack {
                LedgerMark().frame(width: 23, height: 23)
                Text("Review statements").font(.system(size: 22))
                Spacer()
                if let draft = drafts.first(where: { $0.id == selection }),
                   draft.statement != nil, !draft.saved {
                    Button("Review with OpenAI…", systemImage: "sparkles") { aiReview = draft }
                        .buttonStyle(CapsuleAction())
                        .disabled(saving || draft.preview.isEmpty)
                        .help(draft.preview.isEmpty ? "No usable text or statement too long." :
                                "Review the masked text before anything leaves this Mac.")
                }
                if processed < drafts.count {
                    ProgressView(value: Double(processed), total: Double(drafts.count)).frame(width: 110)
                    Text("\(processed) of \(drafts.count)")
                } else if saving {
                    ProgressView().controlSize(.small)
                } else {
                    Text("\(drafts.count) \(drafts.count == 1 ? "file" : "files") · \(drafts.filter { !$0.included }.count) skipped")
                }
            }.padding()
            Divider()
            HStack(spacing: 0) {
                List($drafts, selection: $selection) { $draft in
                    HStack {
                        if draft.statement != nil && !draft.saved {
                            Toggle("Include", isOn: $draft.included).labelsHidden()
                        } else if draft.saved {
                            Image(systemName: "checkmark.circle")
                        } else if draft.error != nil {
                            Image(systemName: "exclamationmark.triangle")
                        }
                        VStack(alignment: .leading, spacing: 3) {
                            Text(draft.url.lastPathComponent).lineLimit(1).truncationMode(.middle)
                            Text(draft.status).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                        }
                    }.tag(draft.id).padding(.vertical, 4)
                }
                .listStyle(.sidebar).scrollContentBackground(.hidden)
                .frame(width: 220).background(Color.sidebar)
                Divider()
                if let index = drafts.firstIndex(where: { $0.id == selection }) {
                    detail(index).id(drafts[index].id).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    ContentUnavailableView("Choose a file", systemImage: "doc")
                }
            }.disabled(saving)
            Divider()
            HStack {
                Label("Check every selected PDF against its rows before importing.", systemImage: "lock")
                    .foregroundStyle(.secondary).font(.callout)
                Spacer()
                Button(drafts.contains(where: \.saved) ? "Done" : "Cancel") { dismiss() }
                    .buttonStyle(CapsuleAction())
                    .keyboardShortcut(.cancelAction)
                Button("Import \(pending.count)") { Task { await save() } }
                    .buttonStyle(CapsuleAction(prominent: true))
                    .disabled(processed != drafts.count || pending.isEmpty ||
                              pending.contains { $0.statement?.validationError != nil })
            }.padding().disabled(saving)
        }
        .background(Color.paper).tint(Color.action)
        .frame(minWidth: 832, idealWidth: 940, minHeight: 520, idealHeight: 610)
        .interactiveDismissDisabled()
        .task { await scan() }
        .sheet(item: $aiReview) { draft in
            if let original = draft.statement, let index = drafts.firstIndex(where: { $0.id == draft.id }) {
                OpenAIReview(original: original, preview: $drafts[index].preview, apiKey: $apiKey) {
                    try await reader.original(draft.url, matching: original.id)
                } apply: { proposal in
                    apply(proposal, at: index)
                }
            }
        }
    }

    private func apply(_ proposal: Statement, at index: Int) {
        drafts[index].statement = proposal
        drafts[index].warnings = ["OpenAI draft. Verify dates, signs, missing rows and transfers against the PDF."]
        let others = library.statements + drafts.compactMap(\.statement).filter { $0.id != proposal.id }
        if let match = others.first(where: { (try? proposal.resembles($0)) == true }) {
            drafts[index].warnings.insert("Possible duplicate of \(match.filename). Unchecked.", at: 0)
            drafts[index].included = false
        }
    }

    @ViewBuilder private func detail(_ index: Int) -> some View {
        let draft = drafts[index]
        if draft.saved {
            ContentUnavailableView("Imported", systemImage: "checkmark.circle")
        } else if let error = draft.error {
            ContentUnavailableView("File skipped", systemImage: "doc.badge.ellipsis",
                                   description: Text(error))
        } else if let statement = Binding($drafts[index].statement) {
            StatementEditor(statement: statement, warnings: draft.warnings) {
                try await reader.original(draft.url, matching: statement.wrappedValue.id)
            }
        } else {
            ProgressView("Reading on this Mac…")
        }
    }

    private func scan() async {
        var known = Dictionary(grouping: library.statements, by: \.month)
        var seen = Set(library.statements.map(\.id))
        for index in drafts.indices {
            if Task.isCancelled { return }
            do {
                let result = try await reader.extract(drafts[index].url, excluding: seen)
                seen.insert(result.statement.id)
                drafts[index].statement = result.statement
                drafts[index].preview = result.preview
                drafts[index].warnings = result.warnings
                if let match = try known[result.statement.month]?.first(where: result.statement.resembles) {
                    drafts[index].warnings.insert("Possible duplicate of \(match.filename). Unchecked to avoid double counting.", at: 0)
                    drafts[index].included = false
                }
                known[result.statement.month, default: []].append(result.statement)
            } catch {
                drafts[index].error = error.localizedDescription
                drafts[index].included = false
            }
            processed += 1
        }
    }

    private func save() async {
        saving = true
        defer { saving = false }
        var latest: Statement?
        var failed = false
        for index in drafts.indices where drafts[index].pending {
            guard let statement = drafts[index].statement else { continue }
            do {
                let data = try await reader.original(drafts[index].url, matching: statement.id)
                try await library.save(statement, pdf: data)
                drafts[index].saved = true
                if statement.month > (latest?.month ?? "") { latest = statement }
            } catch {
                drafts[index].error = error.localizedDescription
                drafts[index].included = false
                selection = drafts[index].id
                failed = true
            }
        }
        if let latest {
            library.refreshSummaries()
            library.currency = latest.currency
            library.select(latest.month)
        }
        if !failed { dismiss() }
    }
}
