import SwiftUI

// v4 design components: buttons, chips, badges, page cards and headers.

// MARK: - Buttons

enum PKButtonKind {
    /// Brand fill, ink text: the main action of a panel or sheet.
    case primary
    /// Ink fill: the toolbar-level "Add" / "New".
    case strong
    /// Surface fill with a border.
    case secondary
    /// Tinted red fill.
    case destructive
}

struct PKButtonStyle: ButtonStyle {
    var kind: PKButtonKind = .secondary
    /// 28 in rows, 36 in panels.
    var height: CGFloat = 28
    var fullWidth = false

    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        let radius: CGFloat = height >= 40 ? 10 : (height >= 34 ? 8 : 7)
        configuration.label
            .font(.system(size: height >= 40 ? 14 : (height >= 34 ? 13 : 12), weight: weight))
            .foregroundStyle(foreground)
            .padding(.horizontal, height >= 34 ? 14 : 10)
            .frame(maxWidth: fullWidth ? .infinity : nil)
            .frame(height: height)
            .background(RoundedRectangle(cornerRadius: radius).fill(fill))
            .overlay {
                if kind == .secondary {
                    RoundedRectangle(cornerRadius: radius).strokeBorder(Theme.Colors.border, lineWidth: 1)
                }
            }
            .opacity(isEnabled ? (configuration.isPressed ? 0.8 : 1) : 0.45)
            .contentShape(RoundedRectangle(cornerRadius: radius))
    }

    private var weight: Font.Weight {
        switch kind {
        case .primary, .destructive: .bold
        case .strong, .secondary: .semibold
        }
    }

    private var foreground: Color {
        switch kind {
        case .primary: Theme.Colors.onBrand
        case .strong: Theme.Colors.onInk
        case .secondary: Theme.Colors.ink
        case .destructive: Theme.Colors.dangerText
        }
    }

    private var fill: Color {
        switch kind {
        case .primary: Theme.Colors.brand
        case .strong: Theme.Colors.ink
        case .secondary: Theme.Colors.surfaceCard
        case .destructive: Theme.Colors.dangerFill
        }
    }
}

extension ButtonStyle where Self == PKButtonStyle {
    static func pk(_ kind: PKButtonKind = .secondary, height: CGFloat = 28, fullWidth: Bool = false) -> PKButtonStyle {
        PKButtonStyle(kind: kind, height: height, fullWidth: fullWidth)
    }
}

// MARK: - Chips and badges

enum RouteChipKind {
    case local, `public`, tailnet, cluster

    var colors: ChipColors {
        switch self {
        case .local: Theme.Colors.chipLocal
        case .public: Theme.Colors.chipPublic
        case .tailnet: Theme.Colors.chipTailnet
        case .cluster: Theme.Colors.chipCluster
        }
    }
}

/// Route / address chip: height 22, radius 6, monospace 11/500.
struct RouteChip: View {
    let label: String
    var kind: RouteChipKind = .local

    var body: some View {
        Text(label)
            .font(.system(size: 11, weight: .medium, design: .monospaced))
            .lineLimit(1)
            .truncationMode(.middle)
            .padding(.horizontal, 7)
            .frame(height: 22)
            .foregroundStyle(kind.colors.fg)
            .background(RoundedRectangle(cornerRadius: Radius.sm).fill(kind.colors.bg))
    }
}

