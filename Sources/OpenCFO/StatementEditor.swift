import OpenCFOStorage
import PDFKit
import SwiftUI

struct StatementCurrencyPicker: View {
    @Binding var currency: String
    private static let codes = (try? StatementParser.currencies()) ?? ["SGD"]

    var body: some View {
        Picker("Currency", selection: $currency) {
            // Older statements can have a manually entered code outside the catalog.
            if !Self.codes.contains(currency) {
                Text(currency.isEmpty ? "Choose…" : currency).tag(currency)
                Divider()
            }
            ForEach(Self.codes, id: \.self) { Text($0) }
        }
        .labelsHidden().pickerStyle(.menu).frame(width: 88)
    }
}

struct StatementEditor: View {
    @Binding var statement: Statement
    let warnings: [String]
    let document: () async throws -> Data
    @State private var showingPDF = false
    @State private var monthError: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(statement.filename).font(.headline).lineLimit(1).truncationMode(.middle)
                Spacer()
                Button("View PDF", systemImage: "doc.text.magnifyingglass") { showingPDF = true }
                    .buttonStyle(CapsuleAction())
            }
            HStack {
                field("Bank", text: $statement.bank)
                VStack(alignment: .leading) {
                    Text("Account").foregroundStyle(.secondary)
                    Picker("Account", selection: $statement.kind) {
                        ForEach(AccountKind.allCases, id: \.self) { Text($0.rawValue) }
                    }.labelsHidden()
                }
                VStack(alignment: .leading) {
                    Text("Currency").foregroundStyle(.secondary)
                    StatementCurrencyPicker(currency: $statement.currency)
                }
            }
            HStack(spacing: 12) {
                Text("Statement month").foregroundStyle(.secondary)
                StatementMonthPicker(month: Binding(get: { statement.month }, set: { month in
                    do {
                        try statement.assignMonth(month)
                        monthError = nil
                    } catch { monthError = error.localizedDescription }
                }))
                if let monthError { Text(monthError).foregroundStyle(Color.outgoing) }
            }
            if !warnings.isEmpty {
                Label(warnings.joined(separator: " "), systemImage: "exclamationmark.triangle")
                    .font(.callout).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
            }
            Divider()
            HStack {
                Text("Transactions (\(statement.entries.count))").font(.headline)
                Spacer()
                Button("Add row", systemImage: "plus") {
                    statement.entries.insert(Entry(date: statement.end, detail: "", cents: 0), at: 0)
                }.buttonStyle(CapsuleAction())
            }
            Text("Use YYYY-MM-DD dates and negative amounts for outflows. Transfers don’t affect totals.")
                .font(.caption).foregroundStyle(.secondary)
            ScrollView {
                LazyVStack {
                    ForEach($statement.entries) { $entry in
                        EditableEntry(entry: $entry) { [id = entry.id] in
                            statement.entries.removeAll { $0.id == id }
                        }
                    }
                }
            }
            if let message = statement.validationError {
                Label(message, systemImage: "info.circle").foregroundStyle(.secondary)
            }
        }
        .padding(18)
        .sheet(isPresented: $showingPDF) { DocumentSheet(load: document) }
    }

    private func field(_ label: String, text: Binding<String>) -> some View {
        VStack(alignment: .leading) {
            Text(label).foregroundStyle(.secondary)
            TextField(label, text: text)
        }
    }
}

private struct EditableEntry: View {
    @Binding var entry: Entry
    let remove: () -> Void
    @State private var amount: String

    init(entry: Binding<Entry>, remove: @escaping () -> Void) {
        _entry = entry
        self.remove = remove
        let value = entry.wrappedValue.cents
        _amount = State(initialValue: value == 0 ? "" : "\(Decimal(value) / 100)")
    }

    var body: some View {
        HStack {
            TextField("Date", text: $entry.date).frame(width: 94)
            TextField("Description", text: $entry.detail)
            CategoryPicker(selection: $entry.category).frame(width: 154)
            TextField("±0.00", text: $amount)
                .multilineTextAlignment(.trailing).monospacedDigit().frame(width: 96)
                .onChange(of: amount) { _, text in
                    entry.cents = Entry.parseCents(text) ?? 0
                }
            Button("Remove row", systemImage: "minus.circle", action: remove)
                .buttonStyle(.borderless).labelStyle(.iconOnly)
        }
        .padding(2)
        .background(entry.valid ? Color.clear : Color.orange.opacity(0.14), in: RoundedRectangle(cornerRadius: 5))
    }
}

struct DocumentSheet: View {
    let load: () async throws -> Data
    @Environment(\.dismiss) private var dismiss
    @State private var pdf: PDFDocument?
    @State private var error: String?

    var body: some View {
        VStack {
            if let pdf {
                DocumentPreview(pdf: pdf)
            } else if let error {
                Text(error)
            } else { ProgressView() }
            HStack {
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
            }.padding()
        }
        .frame(minWidth: 640, minHeight: 480)
        .task {
            do {
                pdf = PDFDocument(data: try await load())
                if pdf == nil { error = "Unable to display this document." }
            } catch { self.error = error.localizedDescription }
        }
    }
}

private struct DocumentPreview: NSViewRepresentable {
    let pdf: PDFDocument
    func makeCoordinator() -> Coordinator { Coordinator() }
    func makeNSView(context: Context) -> PDFView {
        let view = PDFView()
        view.delegate = context.coordinator
        view.document = pdf
        view.autoScales = true
        return view
    }
    func updateNSView(_ view: PDFView, context: Context) {}

    final class Coordinator: NSObject, PDFViewDelegate {
        // Never open external URLs embedded in a bank statement.
        func pdfViewWillClick(onLink sender: PDFView, with url: URL) {}
    }
}
