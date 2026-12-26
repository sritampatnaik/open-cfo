import OpenCFOStorage
import SwiftUI

struct MonthView: View {
    @Bindable var library: Library
    let month: String
    @State private var search = ""
    @State private var category: Category?

    var body: some View {
        let summary = MonthSummary(library.statements, month: month, currency: library.currency)
        let rows = summary.entries.filter {
            (category == nil || ($0.category == category && $0.cents < 0))
                && (search.isEmpty || $0.detail.localizedCaseInsensitiveContains(search)
                    || $0.category.rawValue.localizedCaseInsensitiveContains(search))
        }
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(monthLabel(month)).font(.title.bold())
                Spacer()
                if library.currencies.count > 1 {
                    Picker("Currency", selection: $library.currency) {
                        ForEach(library.currencies, id: \.self) { Text($0) }
                    }.labelsHidden().fixedSize()
                        .onChange(of: library.currency) { _, _ in library.selected = nil }
                } else {
                    Text(library.currency).font(.headline).foregroundStyle(.secondary)
                }
            }.padding()
            HStack {
                metric("Inflow", summary.inflow, .green)
                metric("Outflow", summary.outflow, .primary)
                metric("Net", summary.inflow - summary.outflow, summary.inflow >= summary.outflow ? .green : .orange)
            }.padding(.horizontal)
            Text("Excludes transfers").font(.caption).foregroundStyle(.secondary)
                .padding(.horizontal).padding(.vertical, 8)
            Divider()
            List(selection: $library.selected) {
                if !summary.spending.isEmpty {
                    Section("Spending by category") {
                        ForEach(summary.spending.keys.sorted { summary.spending[$0]! > summary.spending[$1]! }, id: \.self) { key in
                            spendingBar(key, amount: summary.spending[key]!, total: summary.outflow)
                        }
                    }
                }
                Section {
                    HStack {
                        Text("Transactions (\(rows.count))").font(.headline)
                        if let category {
                            Button(category.rawValue, systemImage: "xmark.circle") { self.category = nil }
                                .buttonStyle(.borderless)
                        }
                        Spacer()
                        TextField("Search", text: $search).textFieldStyle(.roundedBorder).frame(maxWidth: 160)
                    }.padding(.vertical, 6)
                    if rows.isEmpty {
                        Text(summary.entries.isEmpty ? "No transactions this month" : "No matching transactions")
                            .foregroundStyle(.secondary).padding(.vertical)
                    }
                    ForEach(rows) { row in
                        HStack(spacing: 12) {
                            Text(row.date.suffix(5)).monospacedDigit().foregroundStyle(.secondary)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(row.detail).lineLimit(1)
                                Text(row.category.rawValue).font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer()
                            Text(money(Decimal(row.cents) / 100, library.currency))
                                .monospacedDigit()
                                .foregroundStyle(row.category == .transfer ? Color.secondary :
                                                 row.cents > 0 ? Color.green : Color.primary)
                        }.padding(.vertical, 3).tag(row.id)
                    }
                }
            }
            .listStyle(.inset)
        }
    }

    private func metric(_ label: String, _ amount: Decimal, _ color: Color) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).foregroundStyle(.secondary)
            Text(money(amount, library.currency)).font(.title2.weight(.medium)).monospacedDigit()
                .foregroundStyle(color).lineLimit(1).minimumScaleFactor(0.65)
        }.frame(maxWidth: .infinity, alignment: .leading)
    }

    private func spendingBar(_ key: Category, amount: Decimal, total: Decimal) -> some View {
        Button {
            category = category == key ? nil : key
            library.selected = nil
        } label: {
            HStack {
                Text(key.rawValue).frame(width: 106, alignment: .leading)
                ProgressView(value: NSDecimalNumber(decimal: amount / total).doubleValue)
                    .progressViewStyle(.linear)
                Text(money(amount, library.currency)).monospacedDigit().frame(minWidth: 90, alignment: .trailing)
            }
            .contentShape(Rectangle())
            .opacity(category == nil || category == key ? 1 : 0.5)
        }.buttonStyle(.plain).help("Filter spending by \(key.rawValue)")
    }
}
