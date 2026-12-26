import OpenCFOStorage
import SwiftUI

struct WorkspaceSidebar: View {
    @Bindable var library: Library
    let categories: [Category]
    let focus: FocusState<Bool>.Binding
    let toggle: () -> Void
    @State private var monthsExpanded = true
    @State private var categoriesExpanded = true

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Button("Hide sidebar", systemImage: "sidebar.left", action: toggle)
                    .labelStyle(.iconOnly).buttonStyle(.plain)
                    .frame(width: 28, height: 24).background(.black.opacity(0.18), in: Capsule())
                    .help("Hide sidebar (⌘S)")
                Spacer()
            }
            .padding(.leading, 87).frame(height: 44)
            .background(WindowDragRegion())
            searchField.padding(.vertical, 10)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 1) {
                    ForEach(LedgerPage.allCases, id: \.self) { page in
                        SidebarItem(title: page.rawValue, symbol: page.symbol,
                                    selected: library.page == page && library.category == nil) {
                            focus.wrappedValue = false
                            library.navigate(page)
                        }
                    }
                    if !library.months.isEmpty {
                        heading("Months", expanded: $monthsExpanded)
                        if monthsExpanded {
                            ForEach(library.months, id: \.self) { month in
                                SidebarItem(title: monthLabel(month), symbol: "calendar",
                                            selected: library.month == month) {
                                    library.select(month)
                                }
                            }
                        }
                    }
                    if !categories.isEmpty {
                        heading("Categories", expanded: $categoriesExpanded)
                        if categoriesExpanded {
                            ForEach(categories, id: \.self) { category in
                                SidebarItem(title: category.rawValue, symbol: "circle.fill",
                                            tint: category.tint, selected: library.category == category) {
                                    library.navigate(.transactions, category: library.category == category ? nil : category)
                                }
                            }
                        }
                    }
                }
            }.scrollIndicators(.never)
            HStack {
                Label("On this Mac", systemImage: "lock").font(.callout).foregroundStyle(.secondary)
                Spacer()
                HStack(spacing: 0) {
                    stepper("Previous month", offset: 1, symbol: "chevron.left")
                    stepper("Next month", offset: -1, symbol: "chevron.right")
                }.padding(3).background(.black.opacity(0.2), in: Capsule())
            }.padding(.horizontal, 6).padding(.vertical, 12)
        }
        .padding(.horizontal, 10)
        .foregroundStyle(.white)
        .environment(\.colorScheme, .dark)
    }

    private var searchField: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").frame(width: 18)
            TextField("Search", text: $library.search)
                .textFieldStyle(.plain).focused(focus)
                .onChange(of: library.search) { _, query in
                    if !query.isEmpty {
                        library.page = .transactions
                        library.category = nil
                        library.closeInspector()
                    }
                }
                .onExitCommand { library.search = ""; focus.wrappedValue = false }
            if library.search.isEmpty {
                Text("⌘K").font(.caption.weight(.medium))
            } else {
                Button("Clear search", systemImage: "xmark.circle.fill") { library.search = "" }
                    .labelStyle(.iconOnly).buttonStyle(.plain)
            }
        }
        .foregroundStyle(.secondary).padding(.horizontal, 8).frame(height: 30)
        .background(.black.opacity(0.20), in: RoundedRectangle(cornerRadius: 9))
        .overlay(RoundedRectangle(cornerRadius: 9).stroke(.white.opacity(focus.wrappedValue ? 0.48 : 0.09)))
        .help("Search this month’s transactions (⌘K)")
    }

    private func heading(_ title: String, expanded: Binding<Bool>) -> some View {
        Button {
            expanded.wrappedValue.toggle()
        } label: {
            HStack(spacing: 4) {
                Text(title).font(.caption.weight(.semibold))
                Image(systemName: "chevron.right").font(.system(size: 8, weight: .semibold))
                    .rotationEffect(.degrees(expanded.wrappedValue ? 90 : 0))
            }.padding(.leading, 8).padding(.top, 14).padding(.bottom, 4)
        }.buttonStyle(.plain).foregroundStyle(.secondary)
    }

    private func stepper(_ title: String, offset: Int, symbol: String) -> some View {
        let months = library.months
        let next = (months.firstIndex(of: library.month ?? "") ?? 0) + offset
        return Button {
            if months.indices.contains(next) { library.select(months[next]) }
        } label: {
            Image(systemName: symbol).font(.caption.weight(.bold)).frame(width: 26, height: 22)
                .contentShape(Rectangle())
        }.buttonStyle(.plain).disabled(!months.indices.contains(next)).help(title).accessibilityLabel(title)
    }
}

private struct SidebarItem: View {
    let title: String
    let symbol: String
    var tint: Color?
    let selected: Bool
    let action: () -> Void
    @State private var hovered = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: symbol).font(.system(size: tint == nil ? 13 : 8))
                    .foregroundStyle(tint ?? .white.opacity(selected ? 1 : 0.68)).frame(width: 18)
                Text(title).lineLimit(1)
                Spacer()
            }
            .padding(.horizontal, 8).frame(height: 28)
            .background(selected ? .black.opacity(0.21) : .white.opacity(hovered ? 0.09 : 0),
                        in: RoundedRectangle(cornerRadius: 9))
            .contentShape(Rectangle())
        }.buttonStyle(.plain).onHover { hovered = $0 }
            .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
