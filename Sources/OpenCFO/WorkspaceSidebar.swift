import OpenCFOStorage
import SwiftUI

struct WorkspaceSidebar: View {
    @Bindable var library: Library
    @Environment(\.openSettings) private var openSettings
    let categories: [Category]
    let focus: FocusState<Bool>.Binding
    let toggle: () -> Void
    @State private var monthsExpanded = true
    @State private var categoriesExpanded = true
    @FocusState private var toggleFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Spacer()
                Button("Hide sidebar", systemImage: "sidebar.left", action: toggle)
                    .labelStyle(.iconOnly).buttonStyle(.plain)
                    .focused($toggleFocused).focusEffectDisabled()
                    .frame(width: 28, height: 24)
                    .foregroundStyle(toggleFocused ? Color.action : .secondary)
                    .background(toggleFocused ? Color.highlight : Color.clear, in: RoundedRectangle(cornerRadius: 6))
                    .help("Hide sidebar (⌘S)")
            }
            .frame(height: 38)
            .background(WindowDragRegion())
            HStack(spacing: 9) {
                LedgerMark().frame(width: 23, height: 23)
                Text("Open CFO").font(.system(size: 17, weight: .medium)).tracking(-0.3)
            }.padding(.leading, 7).padding(.vertical, 8)
            searchField.padding(.vertical, 14)
            ScrollViewReader { proxy in
                ScrollView {
                    navigation
                }
                .scrollIndicators(.never)
                .clipped()
                .onChange(of: library.category) { _, category in
                    if let category, categoriesExpanded {
                        proxy.scrollTo(category)
                    }
                }
            }
            Color.rule.frame(height: 1).padding(.vertical, 6)
            footer
        }
        .padding(.horizontal, 14)
        .foregroundStyle(Color.ink)
    }

    private var navigation: some View {
        LazyVStack(alignment: .leading, spacing: 1) {
            ForEach(LedgerPage.allCases, id: \.self) { page in
                SidebarItem(title: page.rawValue, symbol: page.symbol,
                            selected: library.page == page && library.category == nil) {
                    focus.wrappedValue = false
                    library.navigate(page)
                }
            }
            if !library.months.isEmpty && library.page != .netWorth {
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
            if !categories.isEmpty && library.page != .netWorth {
                heading("Categories", expanded: $categoriesExpanded)
                if categoriesExpanded {
                    ForEach(categories, id: \.self) { category in
                        SidebarItem(title: category.rawValue, symbol: category.symbol,
                                    selected: library.category == category) {
                            library.navigate(.transactions, category: library.category == category ? nil : category)
                        }.id(category)
                    }
                }
            }
        }
    }

    @ViewBuilder private var footer: some View {
        Button {
            library.settingsTab = .ai
            openSettings()
        } label: {
            HStack(spacing: 8) {
                Image(systemName: "gearshape").frame(width: 18)
                Text("Settings")
                Spacer()
                if library.aiSettings?.activeProvider(mode: library.openAIMode) != nil || library.chatModel.provider != nil {
                    Text("AI on").font(.caption).foregroundStyle(Color.incoming)
                }
            }
            .padding(.horizontal, 10).frame(height: 32)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain).foregroundStyle(Color.muted).help("Settings (⌘,)")
        HStack {
            Label("On this Mac", systemImage: "lock").font(.callout).foregroundStyle(.secondary)
            Spacer()
            if library.page != .netWorth {
                HStack(spacing: 0) {
                    stepper("Previous month", offset: 1, symbol: "chevron.left")
                    stepper("Next month", offset: -1, symbol: "chevron.right")
                }.padding(3).background(Color.surface, in: Capsule())
            }
        }.padding(.horizontal, 6).padding(.vertical, 12)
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
                Button("Clear search", systemImage: "xmark.circle.fill") {
                    library.search = ""
                    focus.wrappedValue = false
                }
                    .labelStyle(.iconOnly).buttonStyle(.plain)
            }
        }
        .foregroundStyle(.secondary).padding(.horizontal, 8).frame(height: 32)
        .background(Color.surface, in: RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).stroke(focus.wrappedValue ? Color.action : .rule))
        .accessibilityHint("Search this month’s transactions (⌘K)")
    }

    private func heading(_ title: String, expanded: Binding<Bool>) -> some View {
        Button {
            expanded.wrappedValue.toggle()
        } label: {
            HStack(spacing: 4) {
                Text(title).tracking(0.2).font(.system(size: 12, weight: .medium))
                Image(systemName: "chevron.right").font(.system(size: 8, weight: .semibold))
                    .rotationEffect(.degrees(expanded.wrappedValue ? 90 : 0))
            }.padding(.leading, 8).padding(.top, 21).padding(.bottom, 8)
        }.buttonStyle(.plain).foregroundStyle(Color.muted)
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
    let selected: Bool
    let action: () -> Void
    @State private var hovered = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: symbol).font(.system(size: 13))
                    .foregroundStyle(selected ? Color.ink : .muted).frame(width: 18)
                Text(title).lineLimit(1).fontWeight(selected ? .medium : .regular)
                    .foregroundStyle(selected ? Color.ink : .muted)
                Spacer()
            }
            .padding(.horizontal, 10).frame(height: 32)
            .background(Color.highlight.opacity(selected ? 1 : hovered ? 0.55 : 0),
                        in: RoundedRectangle(cornerRadius: 8))
            .contentShape(Rectangle())
        }.buttonStyle(.plain).onHover { hovered = $0 }
            .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
