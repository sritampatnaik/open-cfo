import OpenCFOStorage
import SwiftUI
import UniformTypeIdentifiers

struct ReportSheet: View {
    enum Source: Identifiable {
        case upload(URL), endowus(String), cpf

        var id: String {
            switch self {
            case .upload(let url): url.absoluteString
            case .endowus(let month): month
            case .cpf: "cpf"
            }
        }

        var width: CGFloat {
            if case .cpf = self { return 514 }
            return 614
        }
    }

    let library: Library
    let source: Source
    @Environment(\.dismiss) private var dismiss
    @State private var document: (report: Report, pdf: Data)?
    @State private var error: String?

    var body: some View {
        Group {
            if let document {
                ReportReview(library: library, source: source, report: document.report, pdf: document.pdf)
            } else {
                VStack(spacing: 16) {
                    if let error {
                        Text(error).foregroundStyle(Color.outgoing)
                    } else {
                        ProgressView("Reading on this Mac…")
                    }
                    Button("Cancel") { dismiss() }.buttonStyle(CapsuleAction()).keyboardShortcut(.cancelAction)
                }
                .padding(24)
                .task { await load() }
            }
        }
        .frame(width: source.width)
        .background(Color.sidebar).foregroundStyle(Color.ink).tint(Color.action)
    }

    private func load() async {
        do {
            switch source {
            case .upload(let url):
                document = try await PDFReader().report(url, kind: "endowus")
            case .endowus(let month):
                document = try await library.savedReport(kind: "endowus", month: month)
            case .cpf:
                guard let reports = library.portfolio?.reports else { throw CocoaError(.fileReadUnknown) }
                if let cpf = reports.cpf {
                    document = try await library.savedReport(kind: "cpf", month: cpf.month)
                } else {
                    document = (.cpf(month: reports.current), Data())
                }
            }
        } catch { self.error = error.localizedDescription }
    }
}

private struct ReportReview: View {
    private enum Confirmation { case replace, remove }

    let library: Library
    let source: ReportSheet.Source
    @State var report: Report
    @State var pdf: Data
    @Environment(\.dismiss) private var dismiss
    @State private var preview = false
    @State private var choosing = false
    @State private var cpfFile: URL?
    @State private var verified = false
    @State private var saving = false
    @State private var confirmation: Confirmation?
    @State private var error: String?

    private var isCPF: Bool { report.kind == "cpf" }
    private var savedCPF: Report? { library.portfolio?.reports?.cpf }
    private var replacing: Bool {
        if isCPF { return savedCPF != nil }
        return library.portfolio?.reports?.months.contains(report.month) == true
    }

    // The saved total comes from Rust. While editing, use its cents parser
    // to show what the checked rows add up to before the user commits them.
    private var subtotal: Decimal? {
        guard !report.rows.isEmpty else { return nil }
        var total = Decimal.zero
        for row in report.rows {
            guard !row.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                  let cents = Entry.parseCents(row.amount), cents >= 0 else { return nil }
            if row.included { total += Decimal(cents) / 100 }
        }
        return total
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            header
            fields
            if let error { Text(error).foregroundStyle(Color.outgoing) }
            footer
        }
        .padding(20)
        .frame(height: isCPF && pdf.isEmpty ? 388 : 464)
        .disabled(saving).interactiveDismissDisabled(saving)
        .sheet(isPresented: $preview) { DocumentSheet { pdf } }
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.pdf]) { result in
            do { cpfFile = try result.get() }
            catch { self.error = error.localizedDescription }
        }
        .task(id: cpfFile) { if let cpfFile { await autofill(cpfFile) } }
        .onChange(of: report) { _, _ in
            verified = false
            error = nil
        }
        .alert(confirmation == .remove ? "Remove CPF?" : isCPF ? "Replace CPF balances?" : "Replace \(monthLabel(report.month))?",
               isPresented: Binding(get: { confirmation != nil }, set: { _ in confirmation = nil }),
               presenting: confirmation) { action in
            Button("Cancel", role: .cancel) {}
            Button(action == .remove ? "Remove" : "Replace", role: .destructive) { submit(action) }
        } message: { action in
            if action == .remove {
                Text("This removes all three CPF balances and any saved PDF from this Mac.")
            } else if isCPF {
                Text("Only one CPF snapshot is kept. This replaces your saved balances and any attached PDF.")
            } else {
                Text("This replaces the saved Endowus report and PDF for this month. Other months won’t change.")
            }
        }
    }

    private var fields: some View {
        ScrollViewReader { scroll in
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    monthAndFile
                    if !report.warning.isEmpty {
                        Label(report.warning, systemImage: "exclamationmark.triangle")
                            .font(.callout).foregroundStyle(Color.outgoing)
                    }
                    if isCPF {
                        cpfBalances
                    } else {
                        investments
                    }
                }.padding(14)
            }
            .onChange(of: report.rows.count) { old, new in
                if !isCPF, new > old, let first = report.rows.first { scroll.scrollTo(first.id) }
            }
        }.paperCard().disabled(cpfFile != nil)
    }

    private var header: some View {
        HStack(spacing: 10) {
            if isCPF {
                Text(savedCPF == nil ? "Add CPF" : "Edit CPF").font(.title2)
                Spacer()
                Link("CPF statements ↗", destination: URL(string: "https://www.cpf.gov.sg/member/ds/statements")!)
                if cpfFile != nil {
                    ProgressView().controlSize(.small)
                } else {
                    Button(pdf.isEmpty ? "Autofill from PDF" : "Change PDF", systemImage: "doc.badge.plus") {
                        choosing = true
                    }.buttonStyle(CapsuleAction())
                }
            } else {
                BrokerLogo(provider: "endowus", name: "Endowus")
                Text("Review statement").font(.title2)
                Spacer()
                Button("Add row", systemImage: "plus") {
                    report.rows.insert(Balance(), at: 0)
                }.buttonStyle(CapsuleAction()).disabled(report.rows.count >= 500)
            }
        }
    }

    @ViewBuilder private var monthAndFile: some View {
        HStack {
            Text(isCPF ? "As of" : "Statement month").foregroundStyle(Color.muted)
            if case .endowus(let month) = source {
                Text(monthLabel(month)).fontWeight(.medium)
            } else {
                StatementMonthPicker(month: $report.month)
            }
            Spacer()
            Label("On this Mac", systemImage: "lock").font(.callout).foregroundStyle(Color.muted)
        }
        if !pdf.isEmpty {
            HStack {
                Text(report.filename).lineLimit(1).truncationMode(.middle).help(report.filename)
                Spacer()
                Button("View PDF", systemImage: "doc.text.magnifyingglass") { preview = true }
                    .buttonStyle(.link).fixedSize()
                if isCPF {
                    Button("Detach PDF", systemImage: "xmark.circle") {
                        var manual = Report.cpf(month: report.month)
                        manual.rows = report.rows
                        report = manual
                        pdf = Data()
                    }.labelStyle(.iconOnly).buttonStyle(.borderless).help("Detach PDF and keep these balances")
                }
            }
        }
    }

    private var cpfBalances: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Enter only uninvested CPF balances in SGD. Don’t count money invested through Endowus again. Enter 0 for an empty account.")
                .font(.callout).foregroundStyle(Color.muted)
            Divider()
            ForEach($report.rows) { $row in
                HStack {
                    Text(row.name)
                    Spacer()
                    Text("SGD").foregroundStyle(Color.muted)
                    amount($row).frame(width: 138)
                }
            }
        }
    }

    private var investments: some View {
        LazyVStack(alignment: .leading, spacing: 10) {
            Text("Include each investment once. Uncheck balances already in Net Worth or counted in another row. Only the latest month counts.")
                .font(.callout).foregroundStyle(Color.muted)
            Divider()
            HStack {
                Text("Include").frame(width: 48)
                Text("Investment").frame(maxWidth: .infinity, alignment: .leading)
                Text("Funding").frame(width: 90, alignment: .leading)
                Text("Value (SGD)").frame(width: 116, alignment: .trailing)
            }.font(.callout).foregroundStyle(Color.muted).padding(.trailing, 30)
            ForEach($report.rows) { $row in
                HStack {
                    Toggle("Include \(row.name)", isOn: $row.included).labelsHidden().frame(width: 48)
                    TextField("Investment name", text: $row.name)
                    Picker("Funding", selection: $row.funding) {
                        ForEach(["Cash", "CPF", "SRS", "Other"], id: \.self) { Text($0) }
                    }.labelsHidden().frame(width: 90)
                    amount($row).frame(width: 116)
                    Button("Remove row", systemImage: "minus.circle") { [id = row.id] in
                        report.rows.removeAll { $0.id == id }
                    }.labelStyle(.iconOnly).buttonStyle(.borderless).frame(width: 22)
                }
            }
        }
    }

    private func amount(_ row: Binding<Balance>) -> some View {
        let text = row.wrappedValue.amount
        let invalid = !text.isEmpty && (Entry.parseCents(text) ?? -1) < 0
        return TextField("0.00", text: row.amount).monospacedDigit()
            .foregroundStyle(invalid ? Color.outgoing : Color.ink)
            .multilineTextAlignment(.trailing).accessibilityLabel("\(row.wrappedValue.name) balance in SGD")
    }

    private var footer: some View {
        let total = subtotal
        let valid = total != nil && !report.month.isEmpty && cpfFile == nil
        return VStack(alignment: .leading, spacing: 10) {
            HStack {
                Toggle("I verified the month and balances", isOn: $verified).disabled(!valid)
                Spacer()
                if let total {
                    Text(money(total, "SGD")).monospacedDigit().font(.headline)
                } else {
                    Text(isCPF ? "Enter all three balances" : "Check each name and SGD value")
                        .font(.callout).foregroundStyle(Color.muted)
                }
            }
            HStack {
                if isCPF && savedCPF != nil {
                    Button("Remove CPF…") { confirmation = .remove }
                        .buttonStyle(.plain).foregroundStyle(Color.outgoing).disabled(cpfFile != nil)
                }
                Spacer()
                Button("Cancel") { dismiss() }.buttonStyle(CapsuleAction()).keyboardShortcut(.cancelAction)
                Button(replacing ? "Save changes…" : "Save") {
                    if replacing { confirmation = .replace } else { submit() }
                }
                .buttonStyle(CapsuleAction(prominent: true)).keyboardShortcut(.defaultAction)
                .disabled(!valid || !verified)
            }
        }
    }

    private func autofill(_ url: URL) async {
        defer { cpfFile = nil }
        error = nil
        do {
            let document = try await PDFReader().report(url, kind: "cpf")
            report = document.report
            pdf = document.pdf
        } catch { self.error = error.localizedDescription }
    }

    private func submit(_ action: Confirmation? = nil) {
        guard !saving else { return }
        saving = true
        Task {
            defer { saving = false }
            do {
                if action == .remove {
                    if let savedCPF { try await library.removeReport(kind: "cpf", month: savedCPF.month) }
                } else {
                    try await library.saveReport(report, pdf: pdf)
                }
                dismiss()
            } catch { self.error = error.localizedDescription }
        }
    }
}
