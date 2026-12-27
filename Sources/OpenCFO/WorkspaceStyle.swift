import SwiftUI

extension Color {
    static func ledger(_ light: Int, _ dark: Int) -> Color {
        Color(nsColor: NSColor(name: nil) { appearance in
            let hex = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? dark : light
            return NSColor(srgbRed: CGFloat(hex >> 16) / 255, green: CGFloat(hex >> 8 & 255) / 255,
                           blue: CGFloat(hex & 255) / 255, alpha: 1)
        })
    }

    static let paper = ledger(0xFFFFFF, 0x181822)
    static let surface = ledger(0xFFFFFF, 0x20202D)
    static let sidebar = ledger(0xFBFCFD, 0x15151F)
    static let ink = ledger(0x1E1E2A, 0xEDEDF3)
    static let muted = ledger(0x60616F, 0xB3B4C2)
    static let action = ledger(0x4F61E3, 0xA4AEFF)
    static let highlight = ledger(0xEEEFF4, 0x323343)
    static let rule = ledger(0xE9EAF0, 0x363745)
    static let incoming = ledger(0x038564, 0x65D6AE)
    static let outgoing = ledger(0xC84C67, 0xFF90A3)
}

struct LedgerMark: View {
    var body: some View {
        Canvas { context, size in
            context.translateBy(x: size.width / 2, y: size.height / 2)
            let r = min(size.width, size.height) / 2
            context.rotate(by: .degrees(40))
            for width in [0.92, 0.63, 0.29] {
                let orbit = CGRect(x: -r * width, y: -r * 0.92, width: 2 * r * width, height: 1.84 * r)
                context.stroke(Path(ellipseIn: orbit), with: .color(.ink), lineWidth: r * 0.105)
            }
        }.accessibilityHidden(true)
    }
}

extension View {
    func framedPage() -> some View {
        background(Color.paper).overlay(alignment: .leading) { Color.rule.frame(width: 1) }
    }

    func paperCard() -> some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        return background(shape.fill(Color.surface)).overlay(shape.strokeBorder(Color.rule))
    }

}

struct CapsuleAction: ButtonStyle {
    var iconOnly = false
    var prominent = false
    var disabledOpacity = 0.45
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 12, weight: .medium))
            .lineLimit(1)
            .padding(.horizontal, iconOnly ? 0 : 13)
            .frame(width: iconOnly ? 32 : nil, height: 32)
            .foregroundStyle(prominent ? Color.paper : .ink)
            .background(prominent ? Color.action : .highlight, in: Capsule())
            .contentShape(Rectangle()).opacity(!enabled ? disabledOpacity : configuration.isPressed ? 0.70 : 1)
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

struct CategoryPicker: View {
    @Binding var selection: Category

    var body: some View {
        Picker("Category", selection: $selection) {
            ForEach(Category.allCases, id: \.self) { category in
                category.label.tag(category)
            }
        }.labelsHidden().pickerStyle(.menu).labelStyle(.titleAndIcon)
    }
}

extension Category {
    var label: Label<Text, Image> { Label(rawValue, systemImage: symbol) }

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
        case .housing: .ledger(0x5266EB, 0x8492FF)
        case .groceries: .ledger(0xA4B1FA, 0xB5BFF8)
        case .shopping: .ledger(0x424870, 0xC1B6FF)
        case .dining: .ledger(0x8480CF, 0x9187DE)
        case .bills: .ledger(0xBED4F3, 0xBDD6FA)
        case .transport: .ledger(0x6484B8, 0x698EC6)
        case .entertainment: .ledger(0xC3BAF5, 0xC3BAF5)
        case .subscriptions: .ledger(0x686D88, 0x797D99)
        case .health: .ledger(0x908CA5, 0xA29DC1)
        case .travel: .ledger(0x7389FC, 0x8598FF)
        case .income, .transfer, .other: .muted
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
