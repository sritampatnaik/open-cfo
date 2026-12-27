import OpenCFOStorage
import SwiftUI

private struct Draft: Identifiable {
    let id = UUID()
    let url: URL
    var preview: (id: String, hint: MonthHint)?
    var month = ""
    var currency = "SGD"
    var review: StatementReview?
    var statement: Statement? { review?.statement }
    var warnings: [String] = []
    var error: String?
    var included = true
    var saved = false

    var ready: Bool { preview != nil && !month.isEmpty && error == nil }
    var pending: Bool { included && !saved && statement != nil }
    var status: String {
        if saved { return "Imported" }
        if let error { return error }
        guard let statement else { return "Waiting…" }
        if review?.validationError != nil { return "Needs details" }
        let count = statement.entries.count
        return "\(statement.bank) · \(statement.month) · \(count) \(count == 1 ? "row" : "rows")"
    }
}

struct ImportSheet: View {
    private enum Stage { case months, review }

    let library: Library
    @Environment(\.dismiss) private var dismiss
    @State private var stage = Stage.months
    @State private var drafts: [Draft]
    @State private var previewing: Draft?
    @State private var selection: UUID?
    @State private var processed = 0
    @State private var saving = false
    @State private var reader: PDFReader
    private let automatic: Bool

    init(library: Library, urls: [URL], snapshot: Library.ImportSnapshot) {
        self.library = library
        _reader = State(initialValue: PDFReader(settings: snapshot.settings) {
            await library.automaticImportsEnabled(for: snapshot)
        })
        automatic = snapshot.automatic
        let items = urls.map { Draft(url: $0) }
        _drafts = State(initialValue: items)
        _selection = State(initialValue: items.first?.id)
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                LedgerMark().frame(width: 23, height: 23)
                Text(stage == .months ? "Confirm month and currency" : "Review statements")
                    .font(.system(size: 22)).tracking(-0.4)
                Spacer()
                if processed < drafts.count {
                    ProgressView(value: Double(processed), total: Double(drafts.count)).frame(width: 110)
                    Text("\(processed) of \(drafts.count)").monospacedDigit()
                } else if saving {
                    ProgressView().controlSize(.small)
                } else if stage == .review {
                    Text("\(drafts.count) \(drafts.count == 1 ? "file" : "files") · \(drafts.filter { !$0.included }.count) skipped")
                }
                Text(stage == .months ? "Step 1 of 2" : "Step 2 of 2")
                    .font(.callout.weight(.medium)).foregroundStyle(Color.muted)
                    .padding(.horizontal, 10).padding(.vertical, 5).background(Color.highlight, in: Capsule())
            }.padding(.horizontal, 20).padding(.vertical, stage == .months ? 20 : 14)
            if stage == .months {
                assignments
            } else {
                review
            }
        }
        .background(Color.paper).tint(Color.action)
        .frame(minWidth: stage == .months ? 790 : 850, idealWidth: stage == .months ? 840 : 940,
               minHeight: stage == .months ? nil : 560, idealHeight: stage == .months ? nil : 650)
        .interactiveDismissDisabled()
        .task(id: stage) { await scan() }
        .sheet(item: $previewing) { draft in
            if let preview = draft.preview {
                DocumentSheet { try await reader.original(draft.url, matching: preview.id) }
            }
        }
    }

    private var assignments: some View {
        let selected = drafts.filter(\.included)
        let ready = processed == drafts.count && !selected.isEmpty && selected.allSatisfy(\.ready)
        return VStack(alignment: .leading, spacing: 0) {
            Text("If the currency is unclear, we use SGD. Next extracts transactions only from the PDFs you include.")
                .foregroundStyle(Color.muted).padding(.bottom, 18)
            VStack(spacing: 0) {
                HStack(spacing: 14) {
                    Text("PDF").frame(maxWidth: .infinity, alignment: .leading)
                    Text("Month source").frame(width: 148, alignment: .leading)
                    Text("Statement month").frame(width: 188, alignment: .leading)
                    Text("Currency").frame(width: 88, alignment: .leading)
                }
                .font(.callout.weight(.medium)).foregroundStyle(Color.muted)
                .padding(.leading, 46).padding(.trailing, 16).frame(height: 34)
                .background(Color.sidebar)
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach($drafts) { $draft in
                            Color.rule.frame(height: 1)
                            MonthAssignmentRow(draft: $draft) { previewing = draft }
                        }
                    }
                }
                .frame(height: CGFloat(min(6, drafts.count)) * 65)
            }
            .clipShape(RoundedRectangle(cornerRadius: 12)).paperCard()
            HStack(spacing: 10) {
                CountBadge(count: selected.count, tint: .action)
                Text("selected")
                if processed < drafts.count {
                    Text("· Checking months and currencies…")
                } else if !selected.isEmpty && !ready {
                    Text("· Choose a month for each selected PDF").foregroundStyle(Color.action)
                } else if drafts.allSatisfy({ $0.error != nil }) {
                    Text("· No new PDFs to import")
                } else if selected.isEmpty {
                    Text("· Include a PDF to continue")
                }
                Spacer()
                Button("Cancel") { dismiss() }.buttonStyle(CapsuleAction()).keyboardShortcut(.cancelAction)
                Button("Next") {
                    guard ready else { return }
                    drafts = selected
                    selection = selected.first?.id
                    processed = 0
                    stage = .review
                }
                .buttonStyle(CapsuleAction(prominent: true))
                .keyboardShortcut(.defaultAction).disabled(!ready)
            }
            .font(.callout).foregroundStyle(Color.muted).padding(.top, 18)
        }.padding(.horizontal, 20).padding(.bottom, 20)
    }

    private var review: some View {
        let pending = drafts.filter(\.pending)
        return VStack(spacing: 0) {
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
                            Text(draft.status).font(.caption).help(draft.status)
                                .foregroundStyle(selection == draft.id ? .primary : .secondary)
                                .lineLimit(draft.error == nil ? 1 : 2)
                                .truncationMode(.middle)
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
                Label("Import saves all selected statements to this Mac.", systemImage: "internaldrive")
                    .foregroundStyle(.secondary).font(.callout)
                Spacer()
                Button(drafts.contains(where: \.saved) ? "Done" : "Cancel") { dismiss() }
                    .buttonStyle(CapsuleAction())
                    .keyboardShortcut(.cancelAction)
                Button("Import \(pending.count)") { Task { await save() } }
                    .buttonStyle(CapsuleAction(prominent: true))
                    .disabled(processed != drafts.count || pending.isEmpty ||
                              pending.contains { $0.review?.validationError != nil })
            }.padding().disabled(saving)
        }
    }

    @ViewBuilder private func detail(_ index: Int) -> some View {
        let draft = drafts[index]
        if draft.saved {
            ContentUnavailableView("Imported", systemImage: "checkmark.circle")
        } else if let error = draft.error {
            ContentUnavailableView("File skipped", systemImage: "doc.badge.ellipsis",
                                   description: Text(error))
        } else if let review = Binding($drafts[index].review) {
            StatementEditor(review: review, warnings: draft.warnings) {
                try await reader.original(draft.url, matching: review.wrappedValue.statement.id)
            }
        } else {
            ProgressView("Reading transactions…")
        }
    }

    private func scan() async {
        // If the sheet reappears, don't repeat completed requests or reset edits.
        let completed = drafts.prefix(processed)
        var known = Dictionary(grouping: library.statements + completed.compactMap(\.statement), by: \.month)
        var seen = Set(library.statements.map(\.id))
        seen.formUnion(completed.compactMap { $0.preview?.id })
        for index in drafts.indices.dropFirst(processed) {
            if Task.isCancelled { return }
            do {
                let draft = drafts[index]
                switch stage {
                case .months:
                    let preview = try await reader.preview(draft.url, excluding: seen, automatic: automatic)
                    try Task.checkCancellation()
                    seen.insert(preview.id)
                    drafts[index].preview = preview
                    drafts[index].month = preview.hint.month
                    drafts[index].currency = preview.hint.currency.isEmpty ? "SGD" : preview.hint.currency
                case .review:
                    guard draft.included, draft.ready, let preview = draft.preview else { return }
                    let result = try await reader.extract(draft.url, excluding: seen, automatic: automatic,
                                                          month: draft.month, currency: draft.currency, matching: preview.id)
                    try Task.checkCancellation()
                    seen.insert(result.statement.id)
                    drafts[index].review = StatementReview(result.statement)
                    drafts[index].warnings = result.warnings
                    if let match = try known[result.statement.month]?.first(where: result.statement.resembles) {
                        drafts[index].warnings.insert("Possible duplicate of \(match.filename). Unchecked to avoid double counting.", at: 0)
                        drafts[index].included = false
                    }
                    known[result.statement.month, default: []].append(result.statement)
                }
            } catch {
                if Task.isCancelled { return }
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

private struct MonthAssignmentRow: View {
    @Binding var draft: Draft
    let viewPDF: () -> Void

    var body: some View {
        HStack(spacing: 14) {
            Toggle("Include \(draft.url.lastPathComponent)", isOn: $draft.included)
                .toggleStyle(.checkbox).labelsHidden().disabled(draft.preview == nil)
            VStack(alignment: .leading, spacing: 4) {
                Button(action: viewPDF) {
                    Label(draft.url.lastPathComponent, systemImage: "doc.text")
                        .lineLimit(1).truncationMode(.middle)
                }
                .buttonStyle(.link).foregroundStyle(Color.action).disabled(draft.preview == nil)
                .help("View \(draft.url.lastPathComponent)")
                if let error = draft.error {
                    Text(error).font(.caption).foregroundStyle(Color.outgoing).lineLimit(2).help(error)
                } else if let bank = draft.preview?.hint.bank, !bank.isEmpty {
                    Text(bank).font(.callout).foregroundStyle(Color.muted).lineLimit(1)
                }
            }.frame(maxWidth: .infinity, alignment: .leading)
            if let hint = draft.preview?.hint {
                let source = draft.month.isEmpty ? "Not detected" : draft.month == hint.month ? hint.source : "Manual"
                Text(draft.included ? source : "Skipped")
                    .font(.callout).foregroundStyle(Color.muted).lineLimit(2)
                    .frame(width: 148, alignment: .leading).help(hint.source)
                StatementMonthPicker(month: $draft.month)
                    .disabled(!draft.included).opacity(draft.included ? 1 : 0.5)
                VStack(spacing: 3) {
                    StatementCurrencyPicker(currency: $draft.currency)
                    Text(draft.currency != hint.currency ? "Manual" : hint.currencyDefaulted ? "Default" : "Detected")
                        .font(.caption).foregroundStyle(Color.muted)
                }
                .disabled(!draft.included).opacity(draft.included ? 1 : 0.5)
            } else if draft.error != nil {
                Label("Skipped", systemImage: "exclamationmark.triangle").foregroundStyle(Color.muted)
            } else {
                Text("Checking PDF…").font(.callout).foregroundStyle(Color.muted)
            }
        }.padding(.horizontal, 16).frame(height: 64)
    }
}
