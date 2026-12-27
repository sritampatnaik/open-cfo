import OpenCFOStorage
import SwiftUI

private enum Editor: Identifiable {
    case position(Position), base, rate(String), prices
    var id: String {
        switch self {
        case .position(let p): p.id ?? p.kind.rawValue
        case .base: "Currency"
        case .rate(let c): c
        case .prices: "Prices"
        }
    }
}

struct NetWorthView: View {
    let library: Library
    @Environment(\.openSettings) private var openSettings
    @State private var editing: Editor?
    @State private var showingCPF = false
    @State private var endowusExpanded = true
    @State private var refreshing: String?
    @State private var error: String?

    var body: some View {
        ScrollView {
            if let p = library.portfolio {
                VStack(alignment: .leading, spacing: 22) {
                    summary(p)
                    actions(p)
                    if p.items.isEmpty && p.brokers.isEmpty && p.reports?.endowus == nil && p.reports?.cpf == nil {
                        Text("Add a balance or set up a brokerage below. Bank and card transactions don’t change Net Worth.")
                            .font(.callout).foregroundStyle(Color.muted)
                    }
                    if !p.providers.isEmpty || !p.brokers.isEmpty || p.reports != nil {
                        brokerages(p)
                    }
                    if let cpf = p.reports?.cpf {
                        VStack(alignment: .leading, spacing: 14) {
                            HStack {
                                Text("CPF").font(.system(size: 17, weight: .medium))
                                Text("As of \(monthLabel(cpf.month))").font(.callout).foregroundStyle(Color.muted)
                                Spacer()
                                reportValue(cpf, base: p.base)
                                Button("Edit") { showingCPF = true }.buttonStyle(CapsuleAction())
                            }
                            reportRows(cpf)
                        }.padding(16).paperCard()
                    }
                    let foreign = p.foreignCurrencies
                    if !foreign.isEmpty {
                        VStack(alignment: .leading, spacing: 10) {
                            Text("Exchange rates").font(.headline)
                            ForEach(foreign, id: \.self) { currency in
                                HStack {
                                    Text("1 \(currency) = \(p.rates[currency] ?? "—") \(p.base)").monospacedDigit()
                                    Spacer()
                                    Button(p.rates[currency] == nil ? "Set rate" : "Edit rate") { editing = .rate(currency) }
                                        .buttonStyle(.link)
                                }
                            }
                        }.padding(16).paperCard()
                    }
                    ForEach(Position.Kind.allCases, id: \.self) { kind in
                        let indices = p.items.indices.filter { p.items[$0].kind == kind }
                        if !indices.isEmpty {
                            VStack(alignment: .leading, spacing: 0) {
                                Text(kind == .stock ? "Stocks" : kind.rawValue)
                                    .font(.system(size: 17, weight: .medium)).padding(.bottom, 12)
                                Divider()
                                ForEach(indices, id: \.self) { index in
                                    row(p.items[index], value: p.values[index], in: p)
                                    Divider()
                                }
                            }
                        }
                    }
                }
                .padding(.horizontal, 26).padding(.vertical, 22)
                .disabled(refreshing != nil)
                .sheet(item: $editing) { editor in
                    BalanceEditor(editor: editor, portfolio: p) { change in
                        try await library.loadPortfolio(change)
                        editing = nil
                    }
                }
                .sheet(isPresented: $showingCPF) { ReportSheet(library: library, source: .cpf) }
            } else if error == nil {
                ProgressView().padding()
            } else {
                Button("Reload") { Task { await load() } }.padding()
            }
        }
        .task { await load() }
        .alert("Net Worth", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })) {
            Button("OK") {}
        } message: { Text(error ?? "") }
    }

    private func load(_ change: PortfolioChange? = nil) async {
        do { try await library.loadPortfolio(change) }
        catch { self.error = error.localizedDescription }
    }

    private func actions(_ p: Portfolio) -> some View {
        HStack(spacing: 8) {
            Button("Add stock", systemImage: "plus") {
                editing = .position(Position(.stock, currency: "USD"))
            }.buttonStyle(CapsuleAction(prominent: true))
            Button("Add savings") { editing = .position(Position(.savings, currency: p.base)) }
            Button("Add debt") { editing = .position(Position(.debt, currency: p.base)) }
            if p.reports != nil && p.reports?.cpf == nil {
                Button("Add CPF") { showingCPF = true }
            }
            Spacer(minLength: 0)
            ViewThatFits(in: .horizontal) {
                Button("US prices", systemImage: "arrow.triangle.2.circlepath") { editing = .prices }.fixedSize()
                Button("US prices", systemImage: "arrow.triangle.2.circlepath") { editing = .prices }
                    .labelStyle(.iconOnly).buttonStyle(CapsuleAction(iconOnly: true))
            }.help("Manage optional Finnhub quotes")
        }.buttonStyle(CapsuleAction())
    }

    private func summary(_ p: Portfolio) -> some View {
        let missing = p.missingValueCount
        return VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text(missing > 0 ? "Partial total" : "Estimated net worth").foregroundStyle(Color.muted)
                Spacer()
                Button("\(p.base)", systemImage: "chevron.down") { editing = .base }
                    .buttonStyle(.plain).foregroundStyle(Color.action).help("Change reporting currency")
            }
            Text(money(Decimal(p.total) / 100, p.base)).font(.system(size: 36, weight: .medium))
                .tracking(-0.8).lineLimit(1).minimumScaleFactor(0.5)
            if missing > 0 {
                Label("\(missing) excluded. Add missing prices or exchange rates below.", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(Color.outgoing).font(.callout)
            }
            Divider()
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 12) { metrics(p) }
                    .frame(minWidth: p.reports?.cpf == nil ? 412 : 530)
                LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 3), spacing: 14) {
                    metrics(p)
                }
            }
        }.padding(22).paperCard()
    }

    @ViewBuilder private func metrics(_ p: Portfolio) -> some View {
        metric("Stocks", cents: p.stocks, base: p.base, color: .action)
        metric("Brokerages", cents: p.brokerTotal, base: p.base, color: .ledger(0x8480CF, 0xC3BAF5))
        metric("Savings", cents: p.savings, base: p.base, color: .incoming)
        if let cpf = p.reports?.cpf {
            metric("CPF", cents: cpf.value, base: p.base, color: .ledger(0x3181A5, 0x74CCF1))
        }
        metric("Debt", cents: -p.debts, base: p.base, color: .outgoing)
    }

    private func brokerages(_ p: Portfolio) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Brokerages", systemImage: "building.columns")
                    .font(.system(size: 17, weight: .medium))
                Spacer()
                if !p.brokers.isEmpty || p.reports?.endowus != nil {
                    Button("Manage brokerages", systemImage: "gearshape") {
                        library.settingsTab = .brokerages
                        openSettings()
                    }.buttonStyle(CapsuleAction())
                }
            }
            if let endowus = p.reports?.endowus {
                Divider()
                DisclosureGroup(isExpanded: $endowusExpanded) {
                    reportRows(endowus).padding(.top, 10)
                } label: {
                    HStack(spacing: 10) {
                        BrokerLogo(provider: "endowus", size: 32)
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Endowus").fontWeight(.medium)
                            Text(monthLabel(endowus.month)).font(.callout).foregroundStyle(Color.muted)
                        }
                        Spacer()
                        reportValue(endowus, base: p.base)
                    }
                }
            } else if p.reports != nil {
                setupRow(provider: "endowus", name: "Endowus", action: "Upload PDF in Settings")
            }
            ForEach(p.providers.filter { provider in !p.brokers.contains { $0.provider == provider.id } }) { provider in
                setupRow(provider: provider.id, name: provider.name, action: "Connect")
            }
            ForEach(p.brokers) { broker in
                Divider()
                DisclosureGroup {
                    brokerDetails(broker)
                } label: {
                    HStack(spacing: 10) {
                        BrokerLogo(provider: broker.provider, size: 32)
                        VStack(alignment: .leading, spacing: 4) {
                            Text(p.providers.first { $0.id == broker.provider }?.name ?? broker.provider)
                                .fontWeight(.medium)
                            Text("All accounts · \(broker.updated)").font(.callout).foregroundStyle(Color.muted)
                        }
                        Spacer()
                        VStack(alignment: .trailing, spacing: 4) {
                            Text(money(Decimal(broker.total) / 100, broker.currency)).font(.body.weight(.medium))
                            if !broker.included {
                                Text("Excluded from total")
                            } else if let value = broker.value {
                                if broker.currency != p.base {
                                    Text("In total: \(money(Decimal(value) / 100, p.base))").foregroundStyle(Color.muted)
                                }
                            } else {
                                Button("Set \(broker.currency) rate") { editing = .rate(broker.currency) }
                                    .buttonStyle(.link)
                            }
                        }
                        .monospacedDigit().font(.callout)
                        .foregroundStyle(broker.included ? Color.ink : Color.muted)
                    }
                }
            }
        }.padding(16).paperCard()
    }

    @ViewBuilder private func setupRow(provider: String, name: String, action: String) -> some View {
        Divider()
        HStack(spacing: 10) {
            BrokerLogo(provider: provider, size: 32)
            Text(name).fontWeight(.medium)
            Spacer()
            Button(action, systemImage: "arrow.up.right") {
                library.settingsTab = .brokerages
                openSettings()
            }.buttonStyle(.link).help("Open Brokerage settings")
        }
    }

    private func reportValue(_ report: Report, base: String) -> some View {
        VStack(alignment: .trailing, spacing: 4) {
            Text(money(Decimal(report.total) / 100, "SGD")).font(.body.weight(.medium))
            if !report.rows.contains(where: \.included) {
                Text("Excluded from total").foregroundStyle(Color.muted)
            } else if let value = report.value {
                if base != "SGD" {
                    Text("In total: \(money(Decimal(value) / 100, base))").foregroundStyle(Color.muted)
                }
            } else {
                Button("Set SGD rate") { editing = .rate("SGD") }.buttonStyle(.link)
            }
        }.font(.callout).monospacedDigit()
    }

    private func reportRows(_ report: Report) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Divider()
            ForEach(report.rows) { row in
                HStack(spacing: 10) {
                    Text(row.name).lineLimit(2).help(row.name)
                    if !row.funding.isEmpty {
                        Text(row.funding).font(.caption.weight(.medium))
                            .padding(.horizontal, 7).padding(.vertical, 3).background(Color.highlight, in: Capsule())
                    }
                    Spacer()
                    if !row.included { Text("Excluded").font(.callout) }
                    if let cents = Entry.parseCents(row.amount) {
                        Text(money(Decimal(cents) / 100, "SGD")).monospacedDigit().fixedSize()
                    }
                }.foregroundStyle(row.included ? Color.ink : Color.muted)
            }
        }
    }

    private func brokerDetails(_ broker: BrokerSnapshot) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("The broker’s total already includes cash and holdings.")
                .font(.callout).foregroundStyle(Color.muted)
            ForEach(broker.cash.indices, id: \.self) { index in
                let cash = broker.cash[index]
                HStack {
                    Text("Cash · \(cash.currency)")
                    Spacer()
                    Text(money(Decimal(cash.amount) / 100, cash.currency))
                }
            }
            if !broker.positions.isEmpty {
                Divider()
                Grid(alignment: .leading, horizontalSpacing: 24, verticalSpacing: 10) {
                    GridRow {
                        Text("Holding").frame(maxWidth: .infinity, alignment: .leading)
                        Text("Quantity").gridColumnAlignment(.trailing)
                        Text("P&L").gridColumnAlignment(.trailing)
                    }.font(.callout).foregroundStyle(Color.muted)
                    ForEach(broker.positions.indices, id: \.self) { index in
                        let holding = broker.positions[index]
                        GridRow {
                            Text(holding.name).lineLimit(2).help(holding.name)
                            Text(holding.quantity)
                            if let profit = holding.profit {
                                Text(money(Decimal(profit) / 100, holding.currency))
                                    .foregroundStyle(profit < 0 ? Color.outgoing : profit > 0 ? Color.incoming : Color.ink)
                            } else {
                                Text("—").foregroundStyle(Color.muted)
                            }
                        }
                    }
                }
            }
        }.monospacedDigit().padding(.top, 10)
    }

    private func metric(_ label: String, cents: Int64?, base: String, color: Color) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Circle().fill(color).frame(width: 7, height: 7)
                Text(label).foregroundStyle(Color.muted)
            }
            Text(cents.map { money(Decimal($0) / 100, base) } ?? "—").font(.system(size: 17, weight: .medium))
                .lineLimit(1).minimumScaleFactor(0.5)
        }.frame(maxWidth: .infinity, alignment: .leading)
    }

    private func row(_ item: Position, value: Int64?, in p: Portfolio) -> some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(item.name).fontWeight(.medium).lineLimit(1).help(item.name)
                if item.kind == .stock {
                    Text("\(item.shares) shares × \(item.amount.isEmpty ? "—" : item.amount) \(item.currency)")
                        .foregroundStyle(Color.muted).font(.callout)
                } else if item.currency != p.base {
                    Text("\(item.amount) \(item.currency)").foregroundStyle(Color.muted).font(.callout)
                }
            }
            Spacer()
            VStack(alignment: .trailing, spacing: 4) {
                if let value {
                    Text(money(Decimal(value) / 100, p.base)).monospacedDigit().fontWeight(.medium)
                } else {
                    Button(item.amount.isEmpty ? "Add price" : "Set rate") {
                        editing = item.amount.isEmpty ? .position(item) : .rate(item.currency)
                    }.buttonStyle(.link)
                }
                if !item.updated.isEmpty { Text(item.updated).font(.caption).foregroundStyle(Color.muted) }
            }
            if p.connected && item.kind == .stock && item.currency == "USD", let id = item.id {
                if refreshing == id {
                    ProgressView().controlSize(.small)
                } else {
                    Button {
                        refreshing = id
                        Task { await load(.refresh(id)); refreshing = nil }
                    } label: { Image(systemName: "arrow.clockwise") }
                        .buttonStyle(CapsuleAction(iconOnly: true)).help("Refresh \(item.name) with Finnhub")
                }
            }
            Button("Edit") { editing = .position(item) }.buttonStyle(CapsuleAction())
        }.padding(.vertical, 12)
    }
}

private struct BalanceEditor: View {
    let editor: Editor
    let portfolio: Portfolio
    let save: (PortfolioChange) async throws -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var item: Position
    @State private var input: String
    @State private var error: String?
    @State private var busy = false
    @State private var removal: PortfolioChange?

    init(editor: Editor, portfolio: Portfolio, save: @escaping (PortfolioChange) async throws -> Void) {
        self.editor = editor
        self.portfolio = portfolio
        self.save = save
        if case .position(let position) = editor {
            _item = State(initialValue: position)
        } else {
            _item = State(initialValue: Position(.stock, currency: portfolio.base))
        }
        switch editor {
        case .base: _input = State(initialValue: portfolio.base)
        case .rate(let c): _input = State(initialValue: portfolio.rates[c] ?? "")
        default: _input = State(initialValue: "")
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            switch editor {
            case .position:
                Text("\(item.id == nil ? "Add" : "Edit") \(item.kind.rawValue.lowercased())").font(.title2)
                Grid(alignment: .leading, horizontalSpacing: 20, verticalSpacing: 14) {
                    if item.kind == .stock {
                        field("Ticker", "AAPL", $item.name)
                        field("Shares", "10.5", $item.shares)
                        field("Price per share", "Optional", $item.amount)
                    } else {
                        field("Account name", item.kind == .debt ? "Loan" : "Savings account", $item.name)
                        field(item.kind == .debt ? "Amount owed" : "Balance", "0.00", $item.amount)
                    }
                    field("Currency", "SGD", $item.currency)
                }
                if item.kind == .stock {
                    Text("Enter the current price, not your purchase price. For US stocks, you can fetch it after saving via US prices.").foregroundStyle(Color.muted)
                } else {
                    Text("Enter the current balance as a positive number. Imported transactions are not added again.").foregroundStyle(Color.muted)
                }
            case .base:
                Text("Reporting currency").font(.title2)
                TextField("SGD", text: $input)
                Text("Changing currency clears saved exchange rates. Your original balances and prices stay the same.").foregroundStyle(Color.muted)
            case .rate(let c):
                Text("Exchange rate").font(.title2)
                HStack {
                    Text("1 \(c) =")
                    TextField("Rate", text: $input)
                    Text(portfolio.base)
                }
                Text("Applies to every \(c) balance until you update it.").foregroundStyle(Color.muted)
            case .prices:
                Text("US stock prices").font(.title2)
                Text("Refresh a USD stock to send its ticker to Finnhub using your personal API key. Share counts, balances and statements stay on this Mac.")
                SecureField(portfolio.connected ? "Replace Finnhub key" : "Finnhub API key", text: $input)
                HStack {
                    Label("Stored in macOS Keychain", systemImage: "lock").foregroundStyle(Color.muted)
                    Spacer()
                    Link("Get a key ↗", destination: URL(string: "https://finnhub.io/register")!)
                }
            }
            if let error { Text(error).foregroundStyle(Color.outgoing) }
            HStack {
                if case .position = editor, let id = item.id {
                    Button("Remove…") { removal = .remove(id) }.buttonStyle(.plain).foregroundStyle(Color.outgoing)
                }
                if case .prices = editor, portfolio.connected {
                    Button("Remove key…") { removal = .disconnect }.buttonStyle(.plain).foregroundStyle(Color.outgoing)
                }
                Spacer()
                if busy { ProgressView().controlSize(.small) }
                Button("Cancel") { dismiss() }.buttonStyle(CapsuleAction()).keyboardShortcut(.cancelAction)
                Button("Save") {
                    switch editor {
                    case .position: submit(.save(item))
                    case .base: submit(.base(input))
                    case .rate(let c): submit(.rate(currency: c, rate: input))
                    case .prices: submit(.connect(input))
                    }
                }.buttonStyle(CapsuleAction(prominent: true)).keyboardShortcut(.defaultAction)
            }
        }
        .disabled(busy).padding(26).frame(width: 440).fixedSize(horizontal: false, vertical: true)
        .background(Color.surface).foregroundStyle(Color.ink).tint(Color.action)
        .alert("Remove this from Open CFO?", isPresented: Binding(get: { removal != nil }, set: { if !$0 { removal = nil } })) {
            Button("Cancel", role: .cancel) {}
            Button("Remove", role: .destructive) { if let removal { submit(removal) } }
        }
    }

    private func field(_ label: String, _ hint: String, _ text: Binding<String>) -> some View {
        GridRow {
            Text(label)
            TextField(hint, text: text).accessibilityLabel(label)
        }
    }

    private func submit(_ change: PortfolioChange) {
        guard !busy else { return }
        busy = true
        Task {
            defer { busy = false }
            do { try await save(change) } catch { self.error = error.localizedDescription }
        }
    }
}
