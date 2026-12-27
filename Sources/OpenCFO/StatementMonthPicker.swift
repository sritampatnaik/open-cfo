import SwiftUI

struct StatementMonthPicker: View {
    @Binding var month: String
    @State private var showingMonths = false
    @State private var year = Self.calendar.component(.year, from: Date())

    private static let calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.locale = .current
        return calendar
    }()

    var body: some View {
        Button {
            // The initial year is only for browsing. An unknown month stays
            // unassigned until the user explicitly picks a month in the grid.
            year = Int(month.prefix(4)) ?? Self.calendar.component(.year, from: Date())
            showingMonths = true
        } label: {
            HStack(spacing: 8) {
                Image(systemName: "calendar").foregroundStyle(Color.action)
                Text(month.isEmpty ? "Choose a month" : monthLabel(month))
                    .foregroundStyle(month.isEmpty ? Color.action : .ink)
                    .lineLimit(1).minimumScaleFactor(0.8)
                Spacer(minLength: 0)
                Image(systemName: "chevron.up.chevron.down").font(.caption).foregroundStyle(Color.muted)
            }
            .padding(.horizontal, 10).frame(width: 188, height: 32)
            .background(Color.surface, in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(month.isEmpty ? Color.action : .rule))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Statement month")
        .accessibilityValue(month.isEmpty ? "Unassigned" : monthLabel(month))
        .popover(isPresented: $showingMonths) {
            VStack(spacing: 12) {
                HStack {
                    Button("Previous year", systemImage: "chevron.left") { year -= 1 }
                        .labelStyle(.iconOnly).disabled(year <= 1900)
                    Spacer()
                    Picker("Year", selection: $year) {
                        ForEach(1900...2199, id: \.self) { Text(String($0)) }
                    }.labelsHidden().fixedSize()
                    Spacer()
                    Button("Next year", systemImage: "chevron.right") { year += 1 }
                        .labelStyle(.iconOnly).disabled(year >= 2199)
                }
                LazyVGrid(columns: Array(repeating: GridItem(.flexible()), count: 3), spacing: 6) {
                    ForEach(1...12, id: \.self) { number in
                        let key = String(format: "%04d-%02d", year, number)
                        Button {
                            if key != month { month = key }
                            showingMonths = false
                        } label: {
                            Text(Self.calendar.shortStandaloneMonthSymbols[number - 1])
                                .frame(maxWidth: .infinity, minHeight: 32)
                                .foregroundStyle(key == month ? Color.paper : .ink)
                                .background(key == month ? Color.action : .highlight, in: RoundedRectangle(cornerRadius: 7))
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(monthLabel(key))
                        .accessibilityAddTraits(key == month ? .isSelected : [])
                    }
                }
            }.frame(width: 218).padding(14)
        }
    }
}
