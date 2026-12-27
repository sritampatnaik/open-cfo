import OpenCFOStorage
import SwiftUI
import UniformTypeIdentifiers

struct EndowusCard: View {
    let library: Library
    let reports: Reports
    @State private var history = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                BrokerLogo(provider: "endowus")
                VStack(alignment: .leading, spacing: 3) {
                    Text("Endowus").font(.system(size: 16, weight: .medium))
                    Text(reports.status).font(.callout).foregroundStyle(Color.muted)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 0)
                EndowusUpload(library: library)
            }
            HStack {
                Link("Where to find monthly PDFs ↗", destination: URL(string: "https://help.endowus.com/hc/en-sg/articles/50801165492761-Where-can-I-see-my-monthly-statements-SG")!)
                Spacer()
                if reports.months.isEmpty {
                    Label("Processed on this Mac", systemImage: "lock").foregroundStyle(Color.muted)
                } else {
                    if !reports.missing.isEmpty {
                        Text("\(reports.missing.count) missing").foregroundStyle(Color.outgoing)
                    }
                    Button("History (\(reports.months.count))", systemImage: "calendar") { history = true }
                        .buttonStyle(.link)
                }
            }.font(.callout)
        }
        .padding(14).paperCard()
        .disabled(library.brokerBusy || !library.ready)
        .sheet(isPresented: $history) { EndowusHistory(library: library) }
    }
}

private struct EndowusUpload: View {
    let library: Library
    @State private var choosing = false
    @State private var upload: ReportSheet.Source?
    @State private var error: String?

    var body: some View {
        Button("Upload PDF", systemImage: "arrow.up.doc") { choosing = true }
            .buttonStyle(CapsuleAction(prominent: true)).fixedSize()
            .fileImporter(isPresented: $choosing, allowedContentTypes: [.pdf]) { result in
                do { upload = .upload(try result.get()) }
                catch { self.error = error.localizedDescription }
            }
            .sheet(item: $upload) { source in ReportSheet(library: library, source: source) }
            .alert("Unable to open PDF", isPresented: Binding(get: { error != nil }, set: { _ in error = nil })) {
                Button("OK") {}
            } message: { Text(error ?? "") }
    }
}

private struct EndowusHistory: View {
    let library: Library
    @Environment(\.dismiss) private var dismiss
    @State private var selection: ReportSheet.Source?
    @State private var removal: String?
    @State private var busy = false
    @State private var showMissing = true
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 12) {
                BrokerLogo(provider: "endowus")
                Text("Endowus history").font(.title2)
                Spacer()
                EndowusUpload(library: library)
            }
            if let reports = library.portfolio?.reports {
                Text(reports.status).fontWeight(.medium)
                HStack {
                    Text("Only the latest month counts in Net Worth.")
                    Spacer()
                    if !reports.missing.isEmpty {
                        Toggle("Show \(reports.missing.count) missing", isOn: $showMissing)
                    }
                }.font(.callout).foregroundStyle(Color.muted)
                let missing = Set(showMissing ? reports.missing : [])
                let months = (reports.months + missing).sorted(by: >)
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(months, id: \.self) { month in
                            HStack {
                                Text(monthLabel(month)).fontWeight(.medium)
                                Spacer()
                                if missing.contains(month) {
                                    Label("Missing", systemImage: "exclamationmark.triangle")
                                        .foregroundStyle(Color.outgoing)
                                } else {
                                    if month == reports.endowus?.month {
                                        Text("Latest").foregroundStyle(Color.incoming)
                                    }
                                    Button("View report") { selection = .endowus(month) }
                                        .buttonStyle(CapsuleAction())
                                    Button("Remove \(monthLabel(month))", systemImage: "trash") { removal = month }
                                        .buttonStyle(CapsuleAction(iconOnly: true)).labelStyle(.iconOnly)
                                        .help("Remove this statement")
                                }
                            }.padding(.horizontal, 14).frame(height: 50)
                            if month != months.last { Divider() }
                        }
                    }
                }
                .frame(height: min(CGFloat(months.count) * 51, 226))
                .paperCard()
            }
            if let error { Text(error).foregroundStyle(Color.outgoing) }
            HStack {
                Spacer()
                Button("Done") { dismiss() }.buttonStyle(CapsuleAction()).keyboardShortcut(.cancelAction)
            }
        }
        .padding(20).frame(width: 516)
        .background(Color.sidebar).foregroundStyle(Color.ink).tint(Color.action)
        .disabled(busy).interactiveDismissDisabled(busy)
        .sheet(item: $selection) { source in ReportSheet(library: library, source: source) }
        .alert("Remove this Endowus statement?", isPresented: Binding(
            get: { removal != nil }, set: { _ in removal = nil }
        ), presenting: removal) { month in
            Button("Cancel", role: .cancel) {}
            Button("Remove", role: .destructive) { remove(month) }
        } message: { month in
            Text("This deletes the saved \(monthLabel(month)) report and PDF from Open CFO. Net Worth will use the latest remaining month.")
        }
    }

    private func remove(_ month: String) {
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                try await library.removeReport(kind: "endowus", month: month)
                if library.portfolio?.reports?.months.isEmpty == true { dismiss() }
            } catch { self.error = error.localizedDescription }
        }
    }
}
