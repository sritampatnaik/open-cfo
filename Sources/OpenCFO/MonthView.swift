import Charts
import OpenCFOStorage
import SwiftUI

struct MonthView: View {
    @Bindable var library: Library
    let summary: MonthSummary
    let rows: [Entry]
    @AppStorage("showFlowBars") private var showFlowBars = false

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
                            Text("Recent transactions").font(.system(size: 17, weight: .medium))
                            Spacer()
                            Button("View all", systemImage: "arrow.right") { library.navigate(.transactions) }
                                .buttonStyle(.link).font(.callout.weight(.medium))
                        }.padding(.bottom, 12)
                    } else if let category = library.category {
                        Button { library.category = nil } label: {
                            HStack {
                                category.label
                                Image(systemName: "xmark.circle")
                            }
                        }.buttonStyle(CapsuleAction()).padding(.bottom, 12)
                    }
                    if rows.isEmpty {
                        ContentUnavailableView("No matching transactions", systemImage: "magnifyingglass")
                    } else {
                        Color.rule.frame(height: 1)
                        ForEach(rows.prefix(overview ? 6 : rows.count)) { row in
                            TransactionRow(row: row, bank: banks[row.id], currency: library.currency,
                                           selected: library.selected == row.id, width: geometry.size.width) {
                                library.inspect(row)
                            }
                            Color.rule.frame(height: 1)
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
        let bars = showFlowBars || history.count < 2
        let spansYears = history.first?.month.prefix(4) != history.last?.month.prefix(4)
        return VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Net cash flow").font(.system(size: 15, weight: .medium))
                Image(systemName: "info.circle").foregroundStyle(Color.muted)
                    .help("Cash flow excludes transfers").accessibilityLabel("Cash flow excludes transfers")
                Spacer()
                if history.count > 1 {
                    HStack(spacing: 0) {
                        chartChoice("Monthly net", symbol: "chart.xyaxis.line", bars: false)
                        chartChoice("Inflow and outflow", symbol: "chart.bar", bars: true)
                    }
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color.rule))
                }
            }
            balance
                .font(.system(size: 30)).tracking(-0.7)
                .lineLimit(1).minimumScaleFactor(0.5)
            HStack(spacing: 16) {
                metric("Inflow", summary.inflow, incoming: true, bars: bars)
                metric("Outflow", summary.outflow, incoming: false, bars: bars)
            }
            Spacer(minLength: 0)
            HStack(alignment: .bottom, spacing: 0) {
                ForEach(history, id: \.month) { key, totals in
                    Button {
                        library.select(key)
                    } label: {
                        VStack(spacing: 8) {
                            if bars {
                                HStack(alignment: .bottom, spacing: 3) {
                                    bar(totals.inflow, max: largest, color: .action)
                                    bar(totals.outflow, max: largest, color: Category.groceries.tint)
                                }
                                .frame(height: 94, alignment: .bottom)
                                .opacity(key == library.month ? 1 : 0.6)
                            } else {
                                Color.clear.frame(height: 94)
                            }
                            let month = String(monthLabel(key).prefix(3))
                            Text(spansYears ? "\(month) ’\(key.dropFirst(2).prefix(2))" : month)
                                .font(.caption.weight(key == library.month ? .medium : .regular))
                                .foregroundStyle(key == library.month ? Color.ink : .muted)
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
                if !bars {
                    netTrend(history).padding(.bottom, 21)
                }
            }
            .padding(.horizontal, -12)
        }
        .padding(20).frame(maxWidth: .infinity).frame(height: 300).paperCard()
    }

    private var balance: Text {
        let format = Decimal.FormatStyle.Currency(code: library.currency).precision(.fractionLength(2))
        let amount = summary.inflow - summary.outflow
        var display = amount.formatted(format.attributed)
        for run in display.runs where run.numberPart == .fraction || run.numberSymbol == .decimalSeparator {
            display[run.range].font = .system(size: 18)
            display[run.range].baselineOffset = 8
        }
        return Text(display)
    }

    private func chartChoice(_ label: String, symbol: String, bars: Bool) -> some View {
        Button {
            showFlowBars = bars
        } label: {
            Image(systemName: symbol).frame(width: 32, height: 28)
                .foregroundStyle(showFlowBars == bars ? Color.action : .muted)
                .background(showFlowBars == bars ? Color.highlight : .clear, in: RoundedRectangle(cornerRadius: 7))
                .contentShape(Rectangle())
        }.buttonStyle(.plain).help(label).accessibilityLabel(label)
            .accessibilityAddTraits(showFlowBars == bars ? .isSelected : [])
    }

    private func netTrend(_ history: [(month: String, summary: MonthSummary)]) -> some View {
        Chart(history, id: \.month) { key, totals in
            let net = NSDecimalNumber(decimal: totals.inflow - totals.outflow).doubleValue
            let x = PlottableValue.value("Month", key)
            let y = PlottableValue.value("Net", net)
            AreaMark(x: x, y: y)
                .interpolationMethod(.monotone)
                .foregroundStyle(LinearGradient(colors: [.action.opacity(0.18), .action.opacity(0.015)],
                                                startPoint: .top, endPoint: .bottom))
            LineMark(x: x, y: y)
                .interpolationMethod(.monotone)
                .lineStyle(StrokeStyle(lineWidth: 1.5))
                .foregroundStyle(Color.action)
            if key == library.month {
                PointMark(x: x, y: y).symbolSize(42).foregroundStyle(Color.action)
            }
        }
        .chartXAxis(.hidden).chartYAxis(.hidden)
        .chartYScale(range: .plotDimension(padding: 6))
        .accessibilityHidden(true)
    }

    private func flowLabel(_ totals: MonthSummary) -> String {
        "Net \(money(totals.inflow - totals.outflow, library.currency)), inflow \(money(totals.inflow, library.currency)), outflow \(money(totals.outflow, library.currency))"
    }

    private func bar(_ amount: Decimal, max: Decimal, color: Color) -> some View {
        let ratio = max > 0 ? NSDecimalNumber(decimal: amount / max).doubleValue : 0
        return RoundedRectangle(cornerRadius: 3)
            .fill(color).frame(maxWidth: 16).frame(height: 94 * ratio)
    }

    private func metric(_ label: String, _ amount: Decimal, incoming: Bool, bars: Bool) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 6) {
                if bars {
                    Circle().fill(incoming ? Color.action : Category.groceries.tint).frame(width: 8, height: 8)
                } else {
                    Image(systemName: incoming ? "arrow.down.left" : "arrow.up.right")
                        .font(.caption).foregroundStyle(incoming ? Color.incoming : .outgoing)
                }
                Text(label).foregroundStyle(Color.muted).font(.callout)
            }
            Text(money(amount, library.currency)).monospacedDigit()
                .lineLimit(1).minimumScaleFactor(0.6)
        }.frame(maxWidth: .infinity, alignment: .leading)
    }

    private var spending: some View {
        let items = summary.spending.sorted {
            $0.value == $1.value ? $0.key.rawValue < $1.key.rawValue : $0.value > $1.value
        }
        return VStack(alignment: .leading, spacing: 12) {
            Text("Spending by category").font(.system(size: 15, weight: .medium))
            if items.isEmpty {
                ContentUnavailableView("No spending", systemImage: "chart.pie")
            } else {
                HStack(spacing: 14) {
                    Chart(items, id: \.key) { category, amount in
                        SectorMark(angle: .value("Spent", NSDecimalNumber(decimal: amount).doubleValue),
                                   innerRadius: .ratio(0.82), angularInset: items.count > 1 ? 0.65 : 0)
                            .cornerRadius(2).foregroundStyle(category.tint)
                            .accessibilityLabel(category.rawValue)
                            .accessibilityValue(money(amount, library.currency))
                    }
                    .frame(maxWidth: 154).aspectRatio(1, contentMode: .fit)
                    .overlay {
                        VStack(spacing: 2) {
                            Text(items.count.formatted()).font(.system(size: 24))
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
                                        Image(systemName: category.symbol).foregroundStyle(category.tint).frame(width: 16)
                                        Text(category.rawValue).lineLimit(1)
                                        Spacer(minLength: 2)
                                        Text(amount.formatted(.number.precision(.fractionLength(2))))
                                            .monospacedDigit().lineLimit(1).minimumScaleFactor(0.6)
                                    }.frame(height: 28).contentShape(Rectangle())
                                }.font(.callout).buttonStyle(.plain)
                                    .help("\(category.rawValue) · \(money(amount, library.currency))")
                            }
                        }
                    }.frame(minWidth: 155)
                }.frame(maxHeight: .infinity)
            }
        }
        .padding(20).frame(maxWidth: .infinity).frame(height: 300).paperCard()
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
                VStack(alignment: .leading, spacing: 2) {
                    Text(row.detail).lineLimit(1)
                    if width < 720 {
                        HStack(spacing: 6) {
                            if width < 570 { row.category.label.id(row.category) }
                            if let bank { Text(bank) }
                        }.font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
                Spacer(minLength: 0)
                if width >= 720 {
                    Text(bank ?? "").foregroundStyle(.secondary).lineLimit(1).frame(width: 100, alignment: .leading)
                }
                if width >= 570 {
                    row.category.label.id(row.category).foregroundStyle(.secondary).lineLimit(1)
                        .frame(width: 132, alignment: .leading)
                }
                Text(row.date.suffix(5)).font(.callout.monospacedDigit()).foregroundStyle(.secondary)
                    .frame(width: 42, alignment: .trailing)
                Text(money(Decimal(row.cents) / 100, currency))
                    .fontWeight(.medium).monospacedDigit().lineLimit(1).minimumScaleFactor(0.65)
                    .foregroundStyle(Color.ink)
                    .frame(width: width >= 570 ? 150 : 118, alignment: .trailing)
            }
            .padding(.horizontal, 8).frame(height: 49)
            .background(Color.highlight.opacity(selected ? 1 : hovered ? 0.5 : 0))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).onHover { hovered = $0 }.help(row.detail)
    }
}
