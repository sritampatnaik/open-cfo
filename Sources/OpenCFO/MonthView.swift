import Charts
import OpenCFOStorage
import SwiftUI

struct MonthView: View {
    @Bindable var library: Library
    let summary: MonthSummary
    let rows: [Entry]

    var body: some View {
        GeometryReader { geometry in
            let compact = geometry.size.width < 780
            let layout = compact ? AnyLayout(VStackLayout(spacing: 16)) : AnyLayout(HStackLayout(spacing: 16))
            let overview = library.page == .overview
            let banks = banksByRow
            // A non-overlay scrollbar takes space only when the list overflows.
            // Reserve that gutter even when a search returns just one row.
            let gutter = NSScroller.preferredScrollerStyle == .legacy
                ? NSScroller.scrollerWidth(for: .regular, scrollerStyle: .legacy) : 0
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if overview {
                        layout {
                            cashFlow
                            spending
                        }
                        .padding(.bottom, 26)
                        HStack {
                            Text("Recent transactions").font(.system(size: 20, design: .serif))
                            Spacer()
                            Button("View all", systemImage: "arrow.right") { library.navigate(.transactions) }
                                .buttonStyle(.link).font(.callout.weight(.medium))
                        }.padding(.bottom, 12)
                    } else if let category = library.category {
                        Button(category.rawValue, systemImage: "xmark.circle") { library.category = nil }
                            .buttonStyle(CapsuleAction()).padding(.bottom, 12)
                    }
                    if rows.isEmpty {
                        ContentUnavailableView("No matching transactions", systemImage: "magnifyingglass")
                    } else {
                        Divider()
                        ForEach(rows.prefix(overview ? 6 : rows.count)) { row in
                            TransactionRow(row: row, bank: banks[row.id], currency: library.currency,
                                           selected: library.selected == row.id, width: geometry.size.width) {
                                library.inspect(row)
                            }
                            Divider()
                        }
                    }
                }
                .padding(.horizontal, compact ? 18 : 28).padding(.vertical, 22)
                .frame(width: max(0, geometry.size.width - gutter))
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    private var cashFlow: some View {
        let history = library.recentSummaries
        let largest = history.reduce(Decimal(0)) { max($0, $1.summary.inflow, $1.summary.outflow) }
        return VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Net cash flow").font(.headline)
                Spacer()
                Text("Excludes transfers").font(.caption).foregroundStyle(.secondary)
            }
            Text(money(summary.inflow - summary.outflow, library.currency))
                .font(.system(size: 34, weight: .medium, design: .serif))
                .lineLimit(1).minimumScaleFactor(0.5)
            HStack(spacing: 16) {
                metric("Inflow", summary.inflow, .forest)
                metric("Outflow", summary.outflow, Category.dining.tint)
            }
            Spacer(minLength: 0)
            HStack(alignment: .bottom, spacing: 3) {
                ForEach(history, id: \.month) { key, totals in
                    Button {
                        library.select(key)
                    } label: {
                        VStack(spacing: 8) {
                            HStack(alignment: .bottom, spacing: 4) {
                                bar(totals.inflow, max: largest, color: .forest)
                                bar(totals.outflow, max: largest, color: Category.dining.tint)
                            }
                            .frame(height: 88, alignment: .bottom)
                            .opacity(key == library.month ? 1 : 0.58)
                            let month = String(monthLabel(key).prefix(3))
                            let spansYears = history.first?.month.prefix(4) != history.last?.month.prefix(4)
                            Text(spansYears ? "\(month) ’\(key.dropFirst(2).prefix(2))" : month)
                                .font(.caption.weight(key == library.month ? .bold : .regular))
                                .lineLimit(1).minimumScaleFactor(0.8)
                        }
                        .frame(maxWidth: .infinity).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(monthLabel(key))
                    .accessibilityValue(flowLabel(totals))
                    .help("\(monthLabel(key)) · \(flowLabel(totals))")
                }
            }
            .background {
                VStack(spacing: 0) {
                    Divider()
                    Spacer()
                    Divider()
                    Spacer()
                    Divider()
                }.padding(.bottom, 21)
            }
        }
        .padding(20).frame(maxWidth: .infinity).frame(height: 284).paperCard()
    }

    private func flowLabel(_ totals: MonthSummary) -> String {
        "Inflow \(money(totals.inflow, library.currency)), outflow \(money(totals.outflow, library.currency))"
    }

    private func bar(_ amount: Decimal, max: Decimal, color: Color) -> some View {
        let ratio = max > 0 ? NSDecimalNumber(decimal: amount / max).doubleValue : 0
        return RoundedRectangle(cornerRadius: 4)
            .fill(color).frame(maxWidth: 21).frame(height: 88 * ratio)
    }

    private func metric(_ label: String, _ amount: Decimal, _ color: Color) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 6) {
                Circle().fill(color).frame(width: 8, height: 8)
                Text(label).foregroundStyle(.secondary).font(.callout)
            }
            Text(money(amount, library.currency)).monospacedDigit().fontWeight(.medium)
                .lineLimit(1).minimumScaleFactor(0.6)
        }.frame(maxWidth: .infinity, alignment: .leading)
    }

    private var spending: some View {
        let items = summary.spending.sorted {
            $0.value == $1.value ? $0.key.rawValue < $1.key.rawValue : $0.value > $1.value
        }
        return VStack(alignment: .leading, spacing: 12) {
            Text("Spending by category").font(.headline)
            if items.isEmpty {
                ContentUnavailableView("No spending", systemImage: "chart.pie")
            } else {
                HStack(spacing: 14) {
                    Chart(items, id: \.key) { category, amount in
                        SectorMark(angle: .value("Spent", NSDecimalNumber(decimal: amount).doubleValue),
                                   innerRadius: .ratio(0.72), angularInset: items.count > 1 ? 1 : 0)
                            .cornerRadius(2).foregroundStyle(category.tint)
                            .accessibilityLabel(category.rawValue)
                            .accessibilityValue(money(amount, library.currency))
                    }
                    .frame(maxWidth: 154).aspectRatio(1, contentMode: .fit)
                    .overlay {
                        VStack(spacing: 2) {
                            Text(items.count.formatted()).font(.system(size: 24, design: .serif))
                            Text(items.count == 1 ? "category" : "categories").font(.caption).foregroundStyle(.secondary)
                        }.accessibilityHidden(true)
                    }
                    ScrollView {
                        VStack(spacing: 0) {
                            ForEach(items, id: \.key) { category, amount in
                                Button {
                                    library.navigate(.transactions, category: category)
                                } label: {
                                    HStack(spacing: 6) {
                                        Circle().fill(category.tint).frame(width: 8, height: 8)
                                        Text(category.rawValue).lineLimit(1)
                                        Spacer(minLength: 2)
                                        Text(amount.formatted(.number.precision(.fractionLength(2))))
                                            .monospacedDigit().lineLimit(1).minimumScaleFactor(0.6)
                                    }.frame(height: 26).contentShape(Rectangle())
                                }.font(.callout).buttonStyle(.plain)
                                    .help("\(category.rawValue) · \(money(amount, library.currency))")
                            }
                        }
                    }.frame(minWidth: 155)
                }.frame(maxHeight: .infinity)
            }
        }
        .padding(20).frame(maxWidth: .infinity).frame(height: 284).paperCard()
    }

    private var banksByRow: [UUID: String] {
        var result: [UUID: String] = [:]
        for statement in library.sources {
            for entry in statement.entries { result[entry.id] = statement.bank }
        }
        return result
    }
}

private struct TransactionRow: View {
    let row: Entry
    let bank: String?
    let currency: String
    let selected: Bool
    let width: CGFloat
    let inspect: () -> Void
    @State private var hovered = false

    var body: some View {
        Button(action: inspect) {
            HStack(spacing: 12) {
                Image(systemName: row.category.symbol).frame(width: 30, height: 30)
                    .background(row.category.tint.opacity(0.18), in: Circle())
                VStack(alignment: .leading, spacing: 2) {
                    Text(row.detail).lineLimit(1).fontWeight(.medium)
                    if width < 720 {
                        Text([bank, width < 570 ? row.category.rawValue : nil].compactMap { $0 }.joined(separator: " · "))
                            .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
                Spacer(minLength: 0)
                if width >= 720 {
                    Text(bank ?? "").foregroundStyle(.secondary).lineLimit(1).frame(width: 100, alignment: .leading)
                }
                if width >= 570 {
                    Text(row.category.rawValue).foregroundStyle(.secondary).frame(width: 104, alignment: .leading)
                }
                Text(row.date.suffix(5)).font(.callout.monospacedDigit()).foregroundStyle(.secondary)
                    .frame(width: 42, alignment: .trailing)
                Text(money(Decimal(row.cents) / 100, currency))
                    .fontWeight(.medium).monospacedDigit().lineLimit(1).minimumScaleFactor(0.65)
                    .foregroundStyle(row.cents > 0 ? Color.forest : .ink)
                    .frame(width: width >= 570 ? 150 : 118, alignment: .trailing)
            }
            .padding(.horizontal, 8).frame(height: 49)
            .background(Color.highlight.opacity(selected ? 1 : hovered ? 0.5 : 0))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).onHover { hovered = $0 }.help(row.detail)
    }
}
