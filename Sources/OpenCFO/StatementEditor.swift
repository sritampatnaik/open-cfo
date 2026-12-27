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
    @Binding var review: StatementReview
    let warnings: [String]
    let document: () async throws -> Data
    @State private var showingDetails = false
    @State private var showingPDF = false
    @State private var filter: StatementFlow.Direction?
    @State private var amounts: [UUID: String] = [:]

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 20) {
                tab("Transactions", details: false)
                tab("Statement details", details: true)
                Spacer()
                Button("View PDF", systemImage: "doc.text.magnifyingglass") { showingPDF = true }
                    .buttonStyle(.plain).foregroundStyle(Color.action).help(review.statement.filename)
                if !showingDetails {
                    Button("Add row", systemImage: "plus") {
                        filter = nil
                        let row = Entry(date: review.statement.end, detail: "", cents: 0)
                        review.statement.entries.insert(row, at: 0)
                    }.buttonStyle(CapsuleAction())
                }
            }
            .background(alignment: .bottom) { Color.rule.frame(height: 1) }
            if !warnings.isEmpty {
                ScrollView {
                    Label(warnings.joined(separator: " "), systemImage: "exclamationmark.triangle")
                        .font(.callout).foregroundStyle(.orange).frame(maxWidth: .infinity, alignment: .leading)
                }.frame(maxHeight: 46).padding(.top, 8)
            }
            if showingDetails {
                StatementDetails(statement: $review.statement)
            } else if let flow = review.flow {
                transactions(flow)
            }
            if let message = review.validationError {
                HStack {
                    Label(message, systemImage: "info.circle").foregroundStyle(Color.outgoing)
                    if review.flow?.detailsError != nil {
                        if !showingDetails { Button("Edit details") { showingDetails = true } }
                    } else if showingDetails || filter != nil {
                        Button("Show all rows") { showingDetails = false; filter = nil }
                    }
                }.font(.callout).buttonStyle(.link).padding(.vertical, 5)
            }
        }
        .padding(.horizontal, 20)
        .sheet(isPresented: $showingPDF) { DocumentSheet(load: document) }
    }

    private func tab(_ title: String, details: Bool) -> some View {
        let selected = showingDetails == details
        return Button { showingDetails = details } label: {
            Text(title).fontWeight(.medium).foregroundStyle(selected ? Color.ink : .muted)
                .frame(height: 52).contentShape(Rectangle())
                .overlay(alignment: .bottom) {
                    if selected { Capsule().fill(Color.action).frame(height: 2) }
                }
        }.buttonStyle(.plain).accessibilityAddTraits(selected ? .isSelected : [])
    }

    @ViewBuilder private func transactions(_ flow: StatementFlow) -> some View {
        let statement = review.statement
        HStack(spacing: 4) {
            flowButton(nil, "All", value: statement.entries.count.formatted(), color: .action)
            Spacer(minLength: 0)
            flowButton(.inflow, "Inflow", value: money(flow.inflow, statement.currency), color: .incoming)
            Spacer(minLength: 0)
            flowButton(.outflow, "Outflow", value: money(flow.outflow, statement.currency), color: .outgoing)
            Spacer(minLength: 0)
            flowButton(.transfer, "Transfers", value: flow.transfers.formatted(), color: .muted)
        }.padding(.vertical, 10)
        HStack(spacing: 12) {
            Text("Date").frame(width: 88, alignment: .leading)
            Text("Description").frame(maxWidth: .infinity, alignment: .leading)
            Text("Category").frame(width: 146, alignment: .leading)
            Text("Amount").padding(.trailing, 2).frame(width: 104, alignment: .trailing)
                .help("Use negative amounts for outflows. Totals exclude transfers.")
            Color.clear.frame(width: 16, height: 1)
        }
        .font(.callout).foregroundStyle(Color.muted).padding(.horizontal, 8).frame(height: 30)
        .background(Color.sidebar).overlay(alignment: .bottom) { Color.rule.frame(height: 1) }
        .fixedSize(horizontal: false, vertical: true).zIndex(1)

        ReviewTable(entries: $review.statement.entries, amounts: $amounts, flow: flow, filter: filter)
            .clipped()
    }

    private func flowButton(_ direction: StatementFlow.Direction?, _ title: String,
                            value: String, color: Color) -> some View {
        let selected = filter == direction
        return Button {
            filter = selected ? nil : direction
        } label: {
            HStack(spacing: 5) {
                if direction == .inflow || direction == .outflow {
                    Image(systemName: direction == .inflow ? "arrow.down.left" : "arrow.up.right")
                        .font(.caption.weight(.semibold)).foregroundStyle(color)
                }
                Text(title).foregroundStyle(selected ? color : Color.muted)
                Text(value).fontWeight(.semibold).monospacedDigit().foregroundStyle(color)
                    .minimumScaleFactor(0.65)
            }
            .lineLimit(1).padding(.horizontal, 9).frame(height: 30)
            .background(selected ? color.opacity(0.10) : Color.clear, in: Capsule())
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .help("\(title): \(value) · Filter transactions. Transfers are excluded from totals.")
    }
}

private struct StatementDetails: View {
    @Binding var statement: Statement
    @State private var monthError: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Label(statement.filename, systemImage: "doc.text").font(.headline)
                Divider()
                LabeledContent("Bank") {
                    TextField("Bank name", text: $statement.bank)
                        .textFieldStyle(.roundedBorder).controlSize(.large).frame(width: 188)
                }
                Divider()
                LabeledContent("Account") {
                    Picker("Account", selection: $statement.kind) {
                        ForEach(AccountKind.allCases, id: \.self) { Text($0.rawValue) }
                    }.labelsHidden().frame(width: 188)
                }
                Divider()
                LabeledContent("Currency") { StatementCurrencyPicker(currency: $statement.currency) }
                Divider()
                LabeledContent("Statement month") {
                    StatementMonthPicker(month: Binding(get: { statement.month }, set: { month in
                        do { try statement.assignMonth(month); monthError = nil }
                        catch { monthError = error.localizedDescription }
                    }))
                }
                if let monthError { Text(monthError).foregroundStyle(Color.outgoing) }
            }.padding(.vertical, 24).controlSize(.large)
        }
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
