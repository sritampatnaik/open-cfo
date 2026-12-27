import OpenCFOStorage
import SwiftUI

/// AppKit recycles a fixed set of editors instead of laying out a SwiftUI
/// hosting view, three fields and a category menu for each row we scroll past.
struct ReviewTable: NSViewRepresentable {
    @Binding var entries: [Entry]
    @Binding var amounts: [UUID: String]
    let flow: StatementFlow
    let filter: StatementFlow.Direction?

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSScrollView()
        let table = context.coordinator.table
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.documentView = table
        return scroll
    }

    func updateNSView(_ view: NSScrollView, context: Context) {
        context.coordinator.update(self)
    }

    @MainActor final class Coordinator: NSObject, NSTableViewDataSource, NSTableViewDelegate {
        let table = NSTableView()
        private var model: ReviewTable
        private var indices: [Int] = []
        private var count = 0
        private var editing: UUID?
        private let empty = NSTextField(labelWithString: "")

        init(_ model: ReviewTable) {
            self.model = model
            super.init()
            table.style = .plain
            table.headerView = nil
            table.backgroundColor = .clear
            table.rowHeight = 38
            table.intercellSpacing = .zero
            table.selectionHighlightStyle = .none
            table.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle
            let column = NSTableColumn(identifier: .init("transaction"))
            column.resizingMask = .autoresizingMask
            table.addTableColumn(column)
            table.delegate = self
            table.dataSource = self
            empty.textColor = .secondaryLabelColor
            empty.translatesAutoresizingMaskIntoConstraints = false
            table.addSubview(empty)
            NSLayoutConstraint.activate([
                empty.centerXAnchor.constraint(equalTo: table.centerXAnchor),
                empty.topAnchor.constraint(equalTo: table.topAnchor, constant: 24)
            ])
        }

        func update(_ next: ReviewTable) {
            let reset = model.filter != next.filter || next.entries.count > count
            model = next
            if reset { editing = nil }
            let entries = next.entries
            // Keep the active amount visible through an incomplete or flipped sign.
            let rows = entries.indices.filter {
                next.filter == nil || next.flow.directions[$0] == next.filter || entries[$0].id == editing
            }
            let changed = rows != indices || count != entries.count
            count = entries.count
            indices = rows
            empty.stringValue = count == 0 ? "No transactions found. Add a row to get started." : "No matching transactions."
            empty.isHidden = !rows.isEmpty
            if changed || reset {
                table.reloadData()
                if reset && !rows.isEmpty { table.scrollRowToVisible(0) }
            } else {
                // Never reload a field under the insertion point.
                table.enumerateAvailableRowViews { row, position in
                    if self.indices.indices.contains(position), let cell = row.view(atColumn: 0) as? ReviewCell {
                        self.configure(cell, position: position)
                    }
                }
            }
        }

        func numberOfRows(in tableView: NSTableView) -> Int { indices.count }

        func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
            let id = NSUserInterfaceItemIdentifier("review")
            let cell = table.makeView(withIdentifier: id, owner: self) as? ReviewCell ?? ReviewCell()
            cell.identifier = id
            configure(cell, position: row)
            return cell
        }

        private func configure(_ cell: ReviewCell, position: Int) {
            let index = indices[position]
            guard model.entries.indices.contains(index) else { return }
            let entry = model.entries[index]
            cell.show(entry, amount: model.amounts[entry.id], direction: model.flow.directions[index],
                      invalid: model.flow.invalidRows.contains(index))
            cell.change = { [weak self] action in
                guard let self, model.entries.indices.contains(index), model.entries[index].id == entry.id else { return }
                switch action {
                case .date(let value): model.entries[index].date = value
                case .detail(let value): model.entries[index].detail = value
                case .category(let value): model.entries[index].category = value
                case .amount(let value):
                    editing = entry.id
                    model.amounts[entry.id] = value
                    model.entries[index].cents = Entry.parseCents(value) ?? 0
                case .endAmount:
                    guard editing == entry.id else { return }
                    editing = nil
                    // Let AppKit finish its first-responder handoff before dropping a filtered row.
                    DispatchQueue.main.async { [weak self] in
                        guard let self, model.filter != nil, model.entries.count == model.flow.directions.count else { return }
                        update(model)
                    }
                case .remove:
                    model.amounts[entry.id] = nil
                    model.entries.remove(at: index)
                }
            }
        }
    }
}

private final class ReviewCell: NSTableCellView, NSTextFieldDelegate {
    enum Change {
        case date(String), detail(String), amount(String), endAmount, category(Category), remove
    }
    var change: ((Change) -> Void)?
    private let date = NSTextField()
    private let detail = NSTextField()
    private let amount = NSTextField()
    private let category = NSPopUpButton()
    private let remove = NSButton()
    private var invalid = false

    init() {
        super.init(frame: .zero)
        for (field, hint) in [(date, "YYYY-MM-DD"), (detail, "Description"), (amount, "±0.00")] {
            field.delegate = self
            field.placeholderString = hint
            field.setAccessibilityLabel(hint)
            field.isBordered = false
            field.drawsBackground = false
            field.usesSingleLineMode = true
            field.lineBreakMode = .byTruncatingTail
            addSubview(field)
        }
        date.font = .monospacedDigitSystemFont(ofSize: 12, weight: .regular)
        date.textColor = NSColor(Color.muted)
        amount.font = .monospacedDigitSystemFont(ofSize: 13, weight: .medium)
        amount.alignment = .right
        amount.setAccessibilityLabel("Amount")
        amount.toolTip = "Use negative amounts for outflows."
        category.isBordered = false
        category.setAccessibilityLabel("Category")
        for value in Category.allCases {
            category.addItem(withTitle: value.rawValue)
            category.lastItem?.image = NSImage(systemSymbolName: value.symbol, accessibilityDescription: nil)
        }
        category.target = self
        category.action = #selector(chooseCategory)
        addSubview(category)
        remove.isBordered = false
        // Tab from an amount should go to the next row, not a destructive action.
        remove.refusesFirstResponder = true
        remove.title = ""
        remove.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: "Remove row")
        remove.contentTintColor = .secondaryLabelColor
        remove.toolTip = "Remove row"
        remove.target = self
        remove.action = #selector(removeRow)
        addSubview(remove)
    }

    required init?(coder: NSCoder) { nil }

    override func layout() {
        super.layout()
        let right = bounds.width - 8
        date.frame = NSRect(x: 8, y: 10, width: 88, height: 18)
        detail.frame = NSRect(x: 108, y: 10, width: max(0, right - 410), height: 18)
        category.frame = NSRect(x: right - 290, y: 6, width: min(146, category.intrinsicContentSize.width + 6), height: 26)
        amount.frame = NSRect(x: right - 132, y: 10, width: 104, height: 18)
        remove.frame = NSRect(x: right - 16, y: 9, width: 16, height: 20)
    }

    override func draw(_ dirtyRect: NSRect) {
        if invalid {
            NSColor.systemOrange.withAlphaComponent(0.12).setFill()
            bounds.fill()
        }
        NSColor(Color.rule).setFill()
        NSRect(x: 0, y: isFlipped ? bounds.height - 1 : 0, width: bounds.width, height: 1).fill()
    }

    func show(_ entry: Entry, amount raw: String?, direction: StatementFlow.Direction, invalid: Bool) {
        if date.currentEditor() == nil { date.stringValue = entry.date }
        if detail.currentEditor() == nil { detail.stringValue = entry.detail }
        detail.toolTip = entry.detail
        if amount.currentEditor() == nil {
            amount.stringValue = raw ?? (entry.cents == 0 ? "" : (Decimal(entry.cents) / 100)
                .formatted(.number.locale(Locale(identifier: "en_US_POSIX")).grouping(.never).precision(.fractionLength(2))))
        }
        amount.textColor = NSColor(direction == .inflow ? Color.incoming : direction == .outflow ? Color.outgoing : Color.ink)
        category.selectItem(withTitle: entry.category.rawValue)
        needsLayout = true
        self.invalid = invalid
        needsDisplay = true
    }

    func controlTextDidChange(_ notification: Notification) {
        guard let field = notification.object as? NSTextField else { return }
        let value = field.stringValue
        change?(field === date ? .date(value) : field === amount ? .amount(value) : .detail(value))
    }

    func controlTextDidEndEditing(_ notification: Notification) {
        if notification.object as? NSTextField === amount { change?(.endAmount) }
    }

    @objc private func chooseCategory() {
        if let value = Category(rawValue: category.titleOfSelectedItem ?? "") { change?(.category(value)) }
    }

    @objc private func removeRow() { change?(.remove) }
}
