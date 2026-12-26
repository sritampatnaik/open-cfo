import SwiftUI

/// The window tint continues behind the translucent page and its edge.
struct WorkspaceTint: View {
    var body: some View {
        LinearGradient(colors: [
            Color(red: 0.22, green: 0.29, blue: 0.41),
            Color(red: 0.33, green: 0.31, blue: 0.51),
            Color(red: 0.48, green: 0.27, blue: 0.38)
        ], startPoint: .topLeading, endPoint: .bottomTrailing)
        .overlay {
            Self.texture?.resizable(resizingMode: .tile).opacity(0.055).allowsHitTesting(false)
        }
        .accessibilityHidden(true)
    }

    private static let texture: Image? = {
        let side = 96
        let data = Data((0..<(side * side)).map { _ in UInt8.random(in: 0...255) })
        guard let source = CGDataProvider(data: data as CFData),
              let tile = CGImage(width: side, height: side, bitsPerComponent: 8, bitsPerPixel: 8,
                                 bytesPerRow: side, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: [],
                                 provider: source, decode: nil, shouldInterpolate: false, intent: .defaultIntent)
        else { return nil }
        return Image(decorative: tile, scale: 1)
    }()
}

extension View {
    func framedPage() -> some View {
        let shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        return background(Color(nsColor: .windowBackgroundColor).opacity(0.86))
            .clipShape(shape)
            .overlay(shape.strokeBorder(.primary.opacity(0.09), lineWidth: 0.5))
            .shadow(color: .black.opacity(0.12), radius: 2, y: 1)
            .padding(5)
    }

    func paperCard(selected: Bool = false) -> some View {
        let shape = RoundedRectangle(cornerRadius: 10, style: .continuous)
        return background {
            shape.fill(Color(nsColor: .controlBackgroundColor).opacity(0.82))
                .shadow(color: .black.opacity(0.06), radius: 2, y: 1)
        }
        .overlay(shape.strokeBorder(selected ? Color.accentColor : .primary.opacity(0.055),
                                    lineWidth: selected ? 1.5 : 0.5))
    }

    func tagStyle() -> some View {
        font(.system(size: 11, weight: .medium))
            .lineLimit(1).foregroundStyle(.secondary)
            .padding(.horizontal, 6).frame(height: 19)
            .background(Color(nsColor: .controlBackgroundColor).opacity(0.75),
                        in: RoundedRectangle(cornerRadius: 5))
            .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(.primary.opacity(0.1), lineWidth: 0.5))
    }
}

struct CapsuleAction: ButtonStyle {
    var iconOnly = false
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 12, weight: .medium))
            .lineLimit(1)
            .padding(.horizontal, iconOnly ? 0 : 13)
            .frame(width: iconOnly ? 28 : nil, height: 28)
            .background {
                Capsule().fill(Color(nsColor: .controlBackgroundColor).opacity(configuration.isPressed ? 0.35 : 0.8))
                    .shadow(color: .black.opacity(0.10), radius: 2, y: 1)
            }
            .overlay(Capsule().strokeBorder(.primary.opacity(0.12), lineWidth: 0.5))
            .contentShape(Capsule()).opacity(enabled ? 1 : 0.45)
    }
}

struct CountBadge: View {
    let count: Int
    var tint: Color = .secondary

    var body: some View {
        Text(count.formatted()).font(.system(size: 11, weight: .semibold))
            .foregroundStyle(tint).padding(.horizontal, 6).frame(height: 17)
            .background(tint.opacity(0.14), in: Capsule())
    }
}

extension Category {
    var tint: Color {
        switch self {
        case .dining: .orange
        case .groceries: .mint
        case .shopping: .blue
        case .transport: .cyan
        case .travel: .indigo
        case .housing: .brown
        case .bills: .red
        case .subscriptions: .purple
        case .health: .pink
        case .entertainment: .yellow
        case .income: .green
        case .transfer: .teal
        case .other: .gray
        }
    }
}

/// Keep custom title rows draggable on macOS 14, including their text.
struct WindowDragRegion: NSViewRepresentable {
    final class DragView: NSView {
        override func mouseDown(with event: NSEvent) { window?.performDrag(with: event) }
    }
    func makeNSView(context: Context) -> NSView { DragView() }
    func updateNSView(_ view: NSView, context: Context) {}
}

struct PanelGrip: View {
    @Binding var width: Double
    let limits: ClosedRange<Double>
    var trailing = false
    @State private var initial: Double?

    var body: some View {
        Color.clear.frame(width: 8).contentShape(Rectangle())
            .onHover { inside in
                if inside { NSCursor.resizeLeftRight.push() } else { NSCursor.pop() }
            }
            .gesture(DragGesture(coordinateSpace: .global).onChanged { value in
                let start = initial ?? width
                initial = start
                let next = start + value.translation.width * (trailing ? -1 : 1)
                width = min(limits.upperBound, max(limits.lowerBound, next))
            }.onEnded { _ in initial = nil })
    }
}
