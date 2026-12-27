import OpenCFOStorage
import SwiftUI

private extension BrokerProvider {
    var setupGuide: URL? { URL(string: guideUrl) }
}

struct BrokerageSettings: View {
    let library: Library
    @State private var error: String?
    @State private var loaded = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text("Brokerages").font(.system(size: 20, weight: .medium))
                    Spacer()
                    Label("Read-only", systemImage: "lock").font(.callout).foregroundStyle(Color.muted)
                }
                if let error {
                    Text(error).foregroundStyle(Color.outgoing)
                    Button("Retry") { Task { await load() } }.buttonStyle(CapsuleAction())
                } else if loaded, let portfolio = library.portfolio {
                    if let reports = portfolio.reports {
                        EndowusCard(library: library, reports: reports)
                    }
                    ForEach(portfolio.providers) { provider in
                        BrokerCard(library: library, provider: provider, portfolio: portfolio)
                    }
                } else {
                    ProgressView().controlSize(.small)
                }
                Label("Credentials stay in macOS Keychain. Open CFO can’t place trades.", systemImage: "key")
                    .font(.callout).foregroundStyle(Color.muted)
            }
            .padding(.horizontal, 26).padding(.vertical, 16)
        }
        .task(id: library.ready) { if library.ready { await load() } }
    }

    private func load() async {
        error = nil
        loaded = false
        do {
            try await library.loadPortfolio()
            loaded = true
        }
        catch { self.error = error.localizedDescription }
    }
}

struct BrokerLogo: View {
    let provider: String
    let name: String
    @Environment(\.colorScheme) private var colorScheme

    private static let images = ["saxo", "endowus"].reduce(into: [String: NSImage]()) { images, key in
        if let data = try? StatementStore.brokerLogo(key) { images[key] = NSImage(data: data) }
    }

    var body: some View {
        if let image = Self.images[provider] {
            let dark = colorScheme == .dark
            Image(nsImage: image)
                .renderingMode(.original).resizable().interpolation(.high).scaledToFit()
                .frame(width: 94, height: 34, alignment: dark ? .center : .leading)
                .padding(.horizontal, dark ? 8 : 0)
                .padding(.vertical, dark ? 5 : 0)
                .background(dark ? Color.white : Color.clear, in: RoundedRectangle(cornerRadius: 7))
                .accessibilityLabel(name)
        } else {
            Text(name).fontWeight(.medium)
        }
    }
}

private struct BrokerCard: View {
    let library: Library
    let provider: BrokerProvider
    let portfolio: Portfolio
    @State private var setup = false
    @State private var confirmDisconnect = false
    @State private var progress: String?
    @State private var error: String?

    private var snapshot: BrokerSnapshot? { portfolio.brokers.first { $0.provider == provider.id } }

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            HStack(spacing: 12) {
                BrokerLogo(provider: provider.id, name: provider.name)
                if let snapshot {
                    Text("Updated \(snapshot.updated)").font(.callout).foregroundStyle(Color.muted)
                } else {
                    Text("Not connected").font(.callout).foregroundStyle(Color.muted)
                }
                Spacer()
                if let progress {
                    ProgressView().controlSize(.small)
                    Text(progress).font(.callout).foregroundStyle(Color.muted)
                } else if snapshot != nil {
                    Label("Connected", systemImage: "checkmark.circle.fill")
                        .font(.callout).foregroundStyle(Color.incoming)
                } else {
                    Button("Connect", systemImage: "plus") { setup = true }
                        .buttonStyle(CapsuleAction(prominent: true))
                }
            }
            if let error { Text(error).foregroundStyle(Color.outgoing) }
            Divider()
            if let snapshot {
                balances(snapshot)
                Divider()
                HStack {
                    Button("Disconnect…") { confirmDisconnect = true }
                        .buttonStyle(.plain).foregroundStyle(Color.outgoing)
                    Spacer()
                    Button("Reconnect") { setup = true }.buttonStyle(CapsuleAction())
                    Button("Refresh", systemImage: "arrow.clockwise") {
                        update(.refresh, "Refreshing balances…")
                    }.buttonStyle(CapsuleAction(prominent: true))
                }
            } else {
                Text("Connect or refresh to update cash and holdings in Net Worth. No background sync.")
                    .font(.callout).foregroundStyle(Color.muted)
                if let guide = provider.setupGuide {
                    Link("\(provider.name) setup guide ↗", destination: guide)
                }
            }
        }
        .padding(14).paperCard().disabled(library.brokerBusy || !library.ready)
        .sheet(isPresented: $setup) {
            BrokerSetup(library: library, provider: provider, reconnecting: snapshot != nil)
        }
        .onChange(of: setup) { _, showing in if showing { error = nil } }
        .alert("Disconnect \(provider.name)?", isPresented: $confirmDisconnect) {
            Button("Cancel", role: .cancel) {}
            Button("Disconnect", role: .destructive) { update(.disconnect, "Disconnecting…") }
        } message: {
            Text("This removes the snapshot and saved credentials from this Mac. It won’t revoke access at \(provider.name). Revoke access separately with your broker.")
        }
    }

    @ViewBuilder private func balances(_ snapshot: BrokerSnapshot) -> some View {
        HStack {
            Text("All accounts").foregroundStyle(Color.muted)
            Spacer()
            Text(money(Decimal(snapshot.total) / 100, snapshot.currency)).font(.headline).monospacedDigit()
        }
        Toggle("Include in Net Worth", isOn: Binding(get: { snapshot.included }, set: {
            update(.include($0), "Updating Net Worth…")
        })).toggleStyle(.switch).controlSize(.small)
        if !portfolio.items.isEmpty {
            Label("Check for duplicates in your manual holdings before including this balance.",
                  systemImage: "exclamationmark.triangle")
                .font(.callout).foregroundStyle(Color.muted)
        }
        if snapshot.included && snapshot.value == nil {
            Text("Set a \(snapshot.currency) rate in Net Worth to include this balance in your \(portfolio.base) total.")
                .font(.callout).foregroundStyle(Color.outgoing)
        }
    }

    private func update(_ change: BrokerChange, _ message: String) {
        guard progress == nil, !library.brokerBusy else { return }
        progress = message
        error = nil
        Task {
            defer { progress = nil }
            do { try await library.updateBroker(provider.id, change) }
            catch { self.error = error.localizedDescription }
        }
    }
}

private struct BrokerSetup: View {
    let library: Library
    let provider: BrokerProvider
    let reconnecting: Bool
    @Environment(\.dismiss) private var dismiss
    @FocusState private var editingKey: Bool
    @State private var appKey = ""
    @State private var copied = false
    @State private var signingIn = false
    @State private var cancelling = false
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Connect \(provider.name)").font(.system(size: 22, weight: .medium))
            if signingIn {
                HStack(spacing: 12) {
                    ProgressView().controlSize(.small)
                    Text(cancelling ? "Cancelling sign-in…" : "Finish signing in with \(provider.name) in your browser. Open CFO will wait up to two minutes.")
                }
            } else {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(provider.steps.indices, id: \.self) { index in
                        let step = provider.steps[index]
                        HStack(alignment: .top, spacing: 10) {
                            Text("\(index + 1)").font(.callout.weight(.semibold))
                                .foregroundStyle(Color.action)
                                .frame(width: 22, height: 22)
                                .background(Color.action.opacity(0.10), in: Circle())
                                .accessibilityLabel("Step \(index + 1)")
                            VStack(alignment: .leading, spacing: 3) {
                                if let url = step.url {
                                    Link(destination: url) {
                                        HStack(spacing: 4) {
                                            Text(step.title)
                                            Image(systemName: "arrow.up.right").font(.caption)
                                        }
                                    }.font(.headline)
                                } else {
                                    Text(step.title).font(.headline)
                                }
                                Text(step.detail).font(.callout).foregroundStyle(Color.muted)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                    }
                    HStack {
                        Text(provider.redirect).font(.system(.callout, design: .monospaced)).textSelection(.enabled)
                        Spacer()
                        Button(copied ? "Copied" : "Copy") {
                            NSPasteboard.general.clearContents()
                            copied = NSPasteboard.general.setString(provider.redirect, forType: .string)
                        }.buttonStyle(.link)
                        .accessibilityLabel(copied ? "Redirect URL copied" : "Copy redirect URL")
                        .task(id: copied) {
                            guard copied else { return }
                            try? await Task.sleep(for: .seconds(2))
                            copied = false
                        }
                    }
                    .padding(.horizontal, 10).frame(height: 28)
                    .background(Color.sidebar, in: RoundedRectangle(cornerRadius: 7))
                    .padding(.leading, 32)
                    if let guide = provider.setupGuide {
                        Divider()
                        Link("Full \(provider.name) setup instructions ↗", destination: guide)
                            .font(.callout)
                    }
                }.padding(14).paperCard()
                VStack(alignment: .leading, spacing: 5) {
                    Text("App Key").font(.headline)
                    SecureField(reconnecting ? "Leave blank to reuse your saved App Key" : "Paste your App Key", text: $appKey)
                        .textFieldStyle(.roundedBorder).accessibilityLabel("App Key")
                        .focused($editingKey)
                        .onAppear { editingKey = true }
                    Text("Never enter a secret or password. You’ll sign in through your browser.")
                        .font(.callout).foregroundStyle(Color.muted)
                }
            }
            if let error { Text(error).foregroundStyle(Color.outgoing) }
            HStack {
                Spacer()
                Button("Cancel") { cancel() }.disabled(cancelling)
                    .buttonStyle(CapsuleAction()).keyboardShortcut(.cancelAction)
                if !signingIn {
                    Button("Sign in with \(provider.name)") { connect() }
                        .buttonStyle(CapsuleAction(prominent: true)).keyboardShortcut(.defaultAction)
                        .disabled(!reconnecting && appKey.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
        .padding(.horizontal, 20).padding(.vertical, 16)
        .frame(width: 510).fixedSize(horizontal: false, vertical: true)
        .background(Color.sidebar).foregroundStyle(Color.ink).tint(Color.action)
        .interactiveDismissDisabled(signingIn)
        .defaultFocus($editingKey, true, priority: .userInitiated)
        .onDisappear { appKey = "" }
    }

    private func connect() {
        let key = appKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !signingIn, reconnecting || !key.isEmpty else { return }
        appKey = ""
        error = nil
        signingIn = true
        Task {
            do {
                try await library.updateBroker(provider.id, .connect(appKey: key))
                dismiss()
            } catch {
                if cancelling { dismiss() }
                else { self.error = error.localizedDescription }
                signingIn = false
            }
        }
    }

    private func cancel() {
        guard signingIn else { dismiss(); return }
        do {
            cancelling = try StatementStore.cancelBroker()
            if !cancelling { error = "No browser request is waiting. If sign-in continues, try Cancel again." }
        } catch { self.error = "Couldn’t cancel sign-in. Try again." }
    }
}
