import OpenCFOStorage
import SwiftUI

struct StatementInspector: View {
    let library: Library
    @State private var preview: Statement?
    @State private var editing: Statement?
    @State private var removing: Statement?
    @State private var updating = false

    var body: some View {
        let sources = library.sources
        let isPanel = library.page != .statements
        VStack(spacing: 0) {
            if isPanel {
                HStack {
                    Text(library.selected == nil ? "Statements" : "Transaction")
                        .font(.system(size: 20))
                    Spacer()
                    Button("Close inspector", systemImage: "xmark", action: library.closeInspector)
                        .labelStyle(.iconOnly).buttonStyle(CapsuleAction(iconOnly: true))
                }.padding(.horizontal, 16).frame(height: 84).background(WindowDragRegion())
                Divider()
            }
            ScrollView {
                if let id = library.selected,
                   let source = sources.first(where: { $0.entries.contains { $0.id == id } }),
                   let row = source.entries.first(where: { $0.id == id }) {
                    VStack(alignment: .leading, spacing: 14) {
                        Label(row.detail, systemImage: row.category.symbol).font(.headline).textSelection(.enabled)
                        Text(money(Decimal(row.cents) / 100, source.currency)).font(.system(size: 24))
                        Divider()
                        LabeledContent("Date", value: row.date)
                        Divider()
                        HStack {
                            Circle().fill(row.category.tint).frame(width: 8, height: 8)
                            Picker("Category", selection: Binding(get: { row.category }, set: { category in
                                changeCategory(category, row: row, in: source)
                            })) {
                                ForEach(Category.allCases, id: \.self) { Text($0.rawValue) }
                            }.labelsHidden().pickerStyle(.menu).buttonStyle(.borderless).disabled(updating)
                        }
                        Divider()
                        Text("Source").font(.headline)
                        info(source)
                        Button("All statements", systemImage: "arrow.left") { library.selected = nil }
                            .buttonStyle(.link).foregroundStyle(Color.action)
                    }.padding(16)
                } else {
                    if sources.isEmpty {
                        Text("Your PDFs and transaction details will appear here.")
                            .foregroundStyle(.secondary).padding()
                    } else {
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: isPanel ? 160 : 270), spacing: 12)],
                                  alignment: .leading, spacing: 12) {
                            ForEach(sources) { statement in info(statement) }
                        }.padding(16)
                    }
                }
            }
        }
        .sheet(item: $preview) { statement in
            DocumentSheet { try await library.document(statement.id) }
        }
        .sheet(item: $editing) { statement in
            EditSheet(library: library, statement: statement)
        }
        .alert("Remove statement?", isPresented: Binding(get: { removing != nil }, set: { _ in removing = nil }),
               presenting: removing) { statement in
            Button("Remove", role: .destructive) { Task { await library.remove(statement) } }
            Button("Cancel", role: .cancel) {}
        } message: { statement in
            Text("This removes the saved copy of \(statement.filename) and all of its transactions. Your original file stays in place.")
        }
    }

    private func info(_ statement: Statement) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Image(systemName: "building.columns").foregroundStyle(Color.action)
                    .frame(width: 32, height: 32).background(Color.highlight, in: Circle())
                VStack(alignment: .leading) {
                    Text(statement.bank).font(.headline)
                    Text(statement.kind.rawValue).font(.callout).foregroundStyle(.secondary)
                }
                Spacer()
                CountBadge(count: statement.entries.count, tint: .action)
            }
            Divider()
            Text("\(statement.start) – \(statement.end)").font(.caption).monospacedDigit()
            if statement.month != library.month {
                Text("Filed in \(monthLabel(statement.month))").font(.caption).foregroundStyle(.secondary)
            }
            Button { preview = statement } label: {
                Label(statement.filename, systemImage: "doc.text").lineLimit(2).truncationMode(.middle)
            }.buttonStyle(.link).foregroundStyle(Color.action)
            HStack {
                Button("Edit") { editing = statement }.buttonStyle(CapsuleAction())
                Spacer()
                Button("Remove statement", systemImage: "trash") { removing = statement }
                    .buttonStyle(.borderless).labelStyle(.iconOnly).help("Remove statement")
            }.disabled(updating)
        }.padding(16).paperCard()
    }

    private func changeCategory(_ category: Category, row: Entry, in source: Statement) {
        guard let index = source.entries.firstIndex(where: { $0.id == row.id }) else { return }
        var updated = source
        updated.entries[index].category = category
        updating = true
        Task {
            defer { updating = false }
            do { try await library.save(updated) }
            catch { library.error = error.localizedDescription }
        }
    }
}

private struct EditSheet: View {
    let library: Library
    @State var statement: Statement
    @State private var error: String?
    @State private var saving = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack {
            StatementEditor(statement: $statement, warnings: []) {
                try await library.document(statement.id)
            }
            Divider()
            HStack {
                if let error { Text(error).foregroundStyle(.red) }
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Save") {
                    saving = true
                    Task {
                        defer { saving = false }
                        do {
                            try await library.save(statement)
                            dismiss()
                        } catch { self.error = error.localizedDescription }
                    }
                }.disabled(statement.validationError != nil).buttonStyle(CapsuleAction(prominent: true))
            }.padding()
        }.frame(minWidth: 650, minHeight: 500).background(Color.paper).tint(Color.action).disabled(saving)
    }
}
