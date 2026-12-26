import OpenCFOStorage
import SwiftUI

struct StatementInspector: View {
    let library: Library
    @State private var preview: Statement?
    @State private var editing: Statement?
    @State private var removing: Statement?
    @State private var updating = false

    var body: some View {
        let sources = library.statements.filter { statement in
            statement.currency == library.currency &&
            (statement.month == library.month || statement.entries.contains { $0.month == library.month })
        }
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                if let id = library.selected,
                   let source = sources.first(where: { $0.entries.contains { $0.id == id } }),
                   let row = source.entries.first(where: { $0.id == id }) {
                    Text("Transaction").font(.headline)
                    Text(row.detail).textSelection(.enabled)
                    Text("\(row.date) · \(source.bank)").foregroundStyle(.secondary)
                    Text(money(Decimal(row.cents) / 100, source.currency)).font(.title2.monospacedDigit())
                    Picker("Category", selection: Binding(get: { row.category }, set: { category in
                        changeCategory(category, row: row, in: source)
                    })) {
                        ForEach(Category.allCases, id: \.self) { Text($0.rawValue) }
                    }.labelsHidden().disabled(updating)
                    Divider()
                    Text("Source").font(.headline)
                    info(source)
                    Button("All statements") { library.selected = nil }.buttonStyle(.link)
                } else {
                    Text("Statements").font(.headline)
                    if sources.isEmpty {
                        Text("Your PDFs and transaction details will appear here.")
                            .foregroundStyle(.secondary)
                    }
                    ForEach(sources) { statement in
                        Divider()
                        info(statement)
                    }
                }
            }.frame(maxWidth: .infinity, alignment: .leading).padding()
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
        VStack(alignment: .leading, spacing: 6) {
            Text(statement.bank).fontWeight(.medium)
            Text(statement.kind.rawValue).foregroundStyle(.secondary)
            Text("\(statement.start) – \(statement.end)").font(.caption).monospacedDigit()
            if statement.month != library.month {
                Text("Filed in \(monthLabel(statement.month))").font(.caption).foregroundStyle(.secondary)
            }
            Button { preview = statement } label: {
                Label(statement.filename, systemImage: "doc.text").lineLimit(2).truncationMode(.middle)
            }.buttonStyle(.link)
            HStack {
                Button("Edit") { editing = statement }
                Spacer()
                Button("Remove statement", systemImage: "trash") { removing = statement }
                    .buttonStyle(.borderless).labelStyle(.iconOnly).help("Remove statement")
            }.disabled(updating)
        }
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
                }.disabled(statement.validationError != nil).buttonStyle(.borderedProminent)
            }.padding()
        }.frame(minWidth: 650, minHeight: 500).disabled(saving)
    }
}
