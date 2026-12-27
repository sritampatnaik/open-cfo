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
    @State private var filter: StatementFlow.Direction?
    @State private var amounts: [UUID: String] = [:]
    @FocusState private var editingAmount: UUID?

    var body: some View {
        let flow = try? statement.cashFlow()
        let directions = Dictionary(zip(statement.entries.map(\.id), flow?.directions ?? []),
                                    uniquingKeysWith: { first, _ in first })
        let hasMatches = filter.map { flow?.directions.contains($0) ?? true } ?? true
        VStack(alignment: .leading, spacing: 9) {
            HStack {
                Text(statement.filename).font(.headline).lineLimit(1).truncationMode(.middle)
                Spacer()
                Button("View PDF", systemImage: "doc.text.magnifyingglass") { showingPDF = true }
                    .buttonStyle(CapsuleAction())
            }
            HStack(alignment: .top, spacing: 12) {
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
                VStack(alignment: .leading) {
                    Text("Statement month").foregroundStyle(.secondary)
                    StatementMonthPicker(month: Binding(get: { statement.month }, set: { month in
                        do {
                            try statement.assignMonth(month)
                            monthError = nil
                        } catch { monthError = error.localizedDescription }
                    }))
                }
            }
            if let monthError { Text(monthError).foregroundStyle(Color.outgoing) }
            if !warnings.isEmpty {
                Label(warnings.joined(separator: " "), systemImage: "exclamationmark.triangle")
                    .font(.callout).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
            }
            if let flow {
                HStack(spacing: 6) {
                    flowButton(nil, "All rows", value: statement.entries.count.formatted(), color: .action)
                    flowButton(.inflow, "Inflow", value: money(flow.inflow, statement.currency), color: .incoming)
                    flowButton(.outflow, "Outflow", value: money(flow.outflow, statement.currency), color: .outgoing)
                    flowButton(.transfer, "Transfers", value: flow.directions.filter { $0 == .transfer }.count.formatted(),
                               color: .muted)
                }
            } else {
                Text("Statement totals unavailable.").foregroundStyle(Color.outgoing)
            }
            HStack {
                Text("Statement totals exclude transfers. Use negative amounts for outflows.")
                    .font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button("Add row", systemImage: "plus") {
                    filter = nil
                    let row = Entry(date: statement.end, detail: "", cents: 0)
                    statement.entries.insert(row, at: 0)
                }.buttonStyle(CapsuleAction())
            }
            ScrollViewReader { scroll in
                ScrollView {
                    LazyVStack(spacing: 5) {
                        if statement.entries.isEmpty || (!hasMatches && editingAmount == nil) {
                            Text(statement.entries.isEmpty ? "No transactions found. Add a row to get started." : "No matching transactions.")
                                .foregroundStyle(Color.muted).padding(.vertical)
                        }
                        ForEach($statement.entries) { $entry in
                            let id = entry.id
                            let direction = directions[id]
                            // Keep the amount field mounted through “-”, zero and sign changes.
                            if filter == nil || direction == filter || editingAmount == id || flow == nil {
                                EditableEntry(entry: $entry, direction: direction, amount: $amounts[id],
                                              editingAmount: $editingAmount) {
                                    amounts[id] = nil
                                    statement.entries.removeAll { $0.id == id }
                                }
                            }
                        }
                    }
                }
                .id(filter)
                .onChange(of: statement.entries.count) { old, new in
                    if new > old, let first = statement.entries.first { scroll.scrollTo(first.id, anchor: .top) }
                }
            }
            if let message = statement.validationError {
                HStack {
                    Label(message, systemImage: "info.circle").foregroundStyle(.secondary)
                    if filter != nil {
                        Button("Show all rows") { filter = nil }.buttonStyle(.link)
                    }
                }
            }
        }
        .padding(18)
        .sheet(isPresented: $showingPDF) { DocumentSheet(load: document) }
    }

    private func flowButton(_ direction: StatementFlow.Direction?, _ title: String,
                            value: String, color: Color) -> some View {
        let selected = filter == direction
        return Button {
            editingAmount = nil
            filter = selected ? nil : direction
        } label: {
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.callout).foregroundStyle(Color.muted)
                Text(value).font(.system(size: 15, weight: .semibold)).monospacedDigit()
                    .foregroundStyle(color).lineLimit(1).minimumScaleFactor(0.7)
            }
            .padding(.horizontal, 10).padding(.vertical, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(selected ? color.opacity(0.08) : Color.surface, in: RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(selected ? color : Color.rule))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .help("\(title): \(value) · Click to filter transactions")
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
    let direction: StatementFlow.Direction?
    @Binding var amount: String?
    @FocusState.Binding var editingAmount: UUID?
    let remove: () -> Void

    var body: some View {
        HStack {
            TextField("YYYY-MM-DD", text: $entry.date).frame(width: 94)
            TextField("Description", text: $entry.detail)
            CategoryPicker(selection: $entry.category).frame(width: 154)
            TextField("±0.00", text: Binding(get: {
                amount ?? (entry.cents == 0 ? "" : "\(Decimal(entry.cents) / 100)")
            }, set: { text in
                amount = text
                entry.cents = Entry.parseCents(text) ?? 0
            }))
                .focused($editingAmount, equals: entry.id)
                .foregroundStyle(direction == .inflow ? Color.incoming : direction == .outflow ? Color.outgoing : Color.ink)
                .multilineTextAlignment(.trailing).monospacedDigit().frame(width: 96)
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
