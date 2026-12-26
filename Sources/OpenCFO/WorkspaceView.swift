import SwiftUI

struct WorkspaceView: View {
    @State private var showsInspector = true

    var body: some View {
        NavigationSplitView {
            List {
                Label("Workspace", systemImage: "square.grid.2x2")
                    .foregroundStyle(.primary, Color.accentColor)
            }
            .listStyle(.sidebar)
            .navigationSplitViewColumnWidth(min: 160, ideal: 210, max: 320)
        } detail: {
            VStack(spacing: 14) {
                Image(systemName: "rectangle.split.3x1")
                    .font(.system(size: 44, weight: .light))
                    .foregroundStyle(.tint)
                    .accessibilityHidden(true)
                Text("Empty workspace")
                    .font(.title2.weight(.medium))
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(.background)
            .inspector(isPresented: $showsInspector) {
                VStack(alignment: .leading) {
                    Text("Inspector")
                        .font(.headline)
                        .padding()
                    Text("No selection")
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                .inspectorColumnWidth(min: 200, ideal: 250, max: 360)
            }
            .toolbar {
                Button {
                    showsInspector.toggle()
                } label: {
                    Label("Toggle Inspector", systemImage: "sidebar.right")
                }
                .help("Toggle Inspector")
                .keyboardShortcut("i", modifiers: [.command, .option])
            }
        }
    }
}
