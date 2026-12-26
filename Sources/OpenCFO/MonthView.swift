import OpenCFOStorage
import SwiftUI

struct MonthView: View {
    @Bindable var library: Library
    let summary: MonthSummary
    let rows: [Entry]

    var body: some View {
        if library.page == .overview {
            overview
        } else {
            transactionList
        }
    }

    private var overview: some View {
        let incoming = summary.entries.filter { $0.cents > 0 && $0.category != .transfer }
        let outgoing = summary.entries.filter { $0.cents < 0 && $0.category != .transfer }
        let banks = self.banks
        return GeometryReader { geometry in
            let width = max(248, (geometry.size.width - 56) / 3)
            ScrollView(.horizontal) {
                HStack(alignment: .top, spacing: 12) {
                    lane("Inflow", symbol: "arrow.down.left.circle.fill", tint: .green, count: incoming.count,
                         value: summary.inflow) {
                        transactionCards(incoming, banks: banks)
                    }
                    lane("Outflow", symbol: "arrow.up.right.circle.fill", tint: .orange, count: outgoing.count,
                         value: summary.outflow) {
                        transactionCards(outgoing, banks: banks)
                    }
                    lane("Net cash flow", symbol: "equal.circle.fill", tint: .blue, count: nil,
                         value: summary.inflow - summary.outflow) {
                        spending
                    }
                }
                .frame(width: width * 3 + 24, height: max(0, geometry.size.height - 32))
                .padding(16)
            }
        }
    }

    private func lane<Content: View>(_ title: String, symbol: String, tint: Color, count: Int?,
                                     value: Decimal, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 9) {
            HStack(spacing: 8) {
                Image(systemName: symbol).foregroundStyle(tint)
                Text(title).font(.headline)
                if let count { CountBadge(count: count) }
                Spacer()
            }
            .padding(.horizontal, 6).padding(.top, 5)
            Text(money(value, library.currency)).font(.title2.weight(.semibold)).monospacedDigit()
                .lineLimit(1).minimumScaleFactor(0.7).padding(.horizontal, 6)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 8) {
                    content()
                }
                .padding(2)
            }.scrollIndicators(.never)
        }
        .padding(8)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(.primary.opacity(0.045), in: RoundedRectangle(cornerRadius: 13, style: .continuous))
    }

    @ViewBuilder private func transactionCards(_ entries: [Entry], banks: [UUID: String]) -> some View {
        if entries.isEmpty {
            Text("No transactions").foregroundStyle(.secondary).padding(6)
        }
        ForEach(entries) { entry in
            Button { library.inspect(entry) } label: {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 6) {
                        Image(systemName: "creditcard").font(.system(size: 10, weight: .semibold))
                            .foregroundStyle(.blue).frame(width: 17, height: 17)
                            .background(.blue.opacity(0.12), in: RoundedRectangle(cornerRadius: 4))
                        Text(entry.date).font(.caption).foregroundStyle(.secondary)
                        Spacer()
                        Text(money(Decimal(entry.cents) / 100, library.currency))
                            .monospacedDigit().fontWeight(.medium).lineLimit(1).minimumScaleFactor(0.7)
                    }
                    Text(entry.detail).font(.body.weight(.medium)).lineLimit(2).multilineTextAlignment(.leading)
                    HStack(spacing: 5) {
                        categoryChip(entry.category)
                        if let bank = banks[entry.id] {
                            Label(bank, systemImage: "building.columns").tagStyle()
                        }
                    }
                }
                .padding(12).paperCard(selected: library.selected == entry.id).contentShape(Rectangle())
            }.buttonStyle(.plain).help(entry.detail)
        }
    }

    private var spending: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Excludes transfers").font(.caption).foregroundStyle(.secondary)
            Divider()
            Text("Spending by category").font(.headline)
            if summary.spending.isEmpty {
                Text("No spending").foregroundStyle(.secondary)
            }
            ForEach(summary.spending.sorted { $0.value > $1.value }, id: \.key) { category, amount in
                Button {
                    library.navigate(.transactions, category: category)
                } label: {
                    VStack(spacing: 8) {
                        HStack {
                            Circle().fill(category.tint).frame(width: 8, height: 8)
                            Text(category.rawValue).fontWeight(.medium)
                            Spacer()
                            Text(money(amount, library.currency)).monospacedDigit()
                        }
                        ProgressView(value: NSDecimalNumber(decimal: amount / summary.outflow).doubleValue)
                            .progressViewStyle(.linear).tint(category.tint)
                    }.padding(12).paperCard().contentShape(Rectangle())
                }.buttonStyle(.plain).help("View \(category.rawValue) transactions")
            }
            Button("All transactions", systemImage: "arrow.right") { library.navigate(.transactions) }
                .buttonStyle(.plain).foregroundStyle(.secondary).padding(5)
        }.padding(.horizontal, 3)
    }

    private var transactionList: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let category = library.category {
                Button(category.rawValue, systemImage: "xmark.circle") { library.category = nil }
                    .buttonStyle(CapsuleAction())
            }
            if rows.isEmpty {
                ContentUnavailableView("No matching transactions", systemImage: "magnifyingglass")
            } else {
                ScrollView {
                    LazyVStack(spacing: 6) {
                        ForEach(rows) { row in
                            Button { library.inspect(row) } label: {
                                HStack(spacing: 10) {
                                    Text(row.date.suffix(5)).font(.caption).foregroundStyle(.secondary)
                                    Text(row.detail).lineLimit(1)
                                    Spacer()
                                    categoryChip(row.category)
                                    Text(money(Decimal(row.cents) / 100, library.currency))
                                        .monospacedDigit().fontWeight(.medium)
                                        .foregroundStyle(row.cents > 0 ? Color.green : .primary)
                                }
                                .padding(12).paperCard(selected: library.selected == row.id)
                                .contentShape(Rectangle())
                            }.buttonStyle(.plain)
                        }
                    }.padding(2)
                }
            }
        }.padding(16)
    }

    private func categoryChip(_ category: Category) -> some View {
        HStack(spacing: 5) {
            Circle().fill(category.tint).frame(width: 7, height: 7)
            Text(category.rawValue)
        }.tagStyle()
    }

    private var banks: [UUID: String] {
        var result: [UUID: String] = [:]
        for statement in library.sources {
            for entry in statement.entries { result[entry.id] = statement.bank }
        }
        return result
    }
}
