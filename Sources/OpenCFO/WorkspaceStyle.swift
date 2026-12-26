import SwiftUI

extension Color {
    static func ledger(_ light: Int, _ dark: Int) -> Color {
        Color(nsColor: NSColor(name: nil) { appearance in
            let hex = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? dark : light
            return NSColor(srgbRed: CGFloat(hex >> 16) / 255, green: CGFloat(hex >> 8 & 255) / 255,
                           blue: CGFloat(hex & 255) / 255, alpha: 1)
        })
    }

    static let paper = ledger(0xFBFAF7, 0x17221F)
    static let surface = ledger(0xFFFFFF, 0x202E29)
    static let sidebar = ledger(0xEFF1EB, 0x111B18)
    static let ink = ledger(0x192F28, 0xEFF4EC)
    static let forest = ledger(0x155644, 0x87D8BB)
    static let highlight = ledger(0xD9E6DB, 0x2C493D)
    static let rule = ledger(0xDFE4DD, 0x394742)
}

struct LedgerMark: View {
    var body: some View {
        Canvas { context, size in
            context.translateBy(x: size.width / 2, y: size.height / 2)
            let r = min(size.width, size.height) / 2
            for _ in 0..<12 {
                let ray = CGRect(x: -r * 0.115, y: -r, width: r * 0.23, height: r * 0.57)
                context.fill(Path(roundedRect: ray, cornerRadius: r * 0.034), with: .color(.forest))
                context.rotate(by: .degrees(30))
            }
        }.accessibilityHidden(true)
    }
}

extension View {
    func framedPage() -> some View {
        background(Color.paper).overlay(alignment: .leading) { Color.rule.frame(width: 1) }
    }

    func paperCard() -> some View {
        let shape = RoundedRectangle(cornerRadius: 16, style: .continuous)
        return background(shape.fill(Color.surface)).overlay(shape.strokeBorder(Color.rule))
    }

}

struct CapsuleAction: ButtonStyle {
    var iconOnly = false
    var prominent = false
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 12, weight: .medium))
            .lineLimit(1)
            .padding(.horizontal, iconOnly ? 0 : 13)
            .frame(width: iconOnly ? 32 : nil, height: 32)
            .foregroundStyle(prominent ? Color.paper : .forest)
            .background(prominent ? Color.forest : .surface, in: RoundedRectangle(cornerRadius: 9))
            .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(prominent ? .clear : Color.rule))
            .contentShape(Rectangle()).opacity(!enabled ? 0.45 : configuration.isPressed ? 0.70 : 1)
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
    var symbol: String {
        switch self {
        case .dining: "fork.knife"
        case .groceries: "basket"
        case .shopping: "bag"
        case .transport: "tram"
        case .travel: "airplane"
        case .housing: "house"
        case .bills: "bolt"
        case .subscriptions: "repeat"
        case .health: "cross.case"
        case .entertainment: "ticket"
        case .income: "arrow.down.left"
        case .transfer: "arrow.left.arrow.right"
        case .other: "ellipsis"
        }
    }

    var tint: Color {
        switch self {
        case .dining: .ledger(0xDE855D, 0xEB9973)
        case .groceries: .ledger(0x80B69D, 0x8BC7AF)
        case .shopping: .ledger(0xA99BCF, 0xBAAAE0)
        case .transport: .ledger(0x729AC2, 0x90B4D7)
        case .travel: .ledger(0x586AA2, 0x8697CF)
        case .housing: .ledger(0x246B5C, 0x52A28E)
        case .bills: .ledger(0xD8A74D, 0xE6B460)
        case .subscriptions: .ledger(0x835C8F, 0xB990C6)
        case .health: .ledger(0xCF8095, 0xE393A6)
        case .entertainment: .ledger(0xB0BA60, 0xBDC971)
        case .income: .forest
        case .transfer: .ledger(0x428E9E, 0x6FB7C7)
        case .other: .ledger(0x85938E, 0xA4B3AE)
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
