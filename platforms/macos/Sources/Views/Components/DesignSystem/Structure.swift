import SwiftUI

extension PKDRoute {
    /// Chip kind for how this route is reached.
    var chipKind: RouteChipKind {
        switch spec.via {
        case "tailscale_serve": .tailnet
        case "kubectl": .cluster
        default: .public
        }
    }
}

/// Mono 10/700 uppercase kind badge (OPEN, CLOSE, CRASH...).
struct KindBadge: View {
    let text: String
    let colors: ChipColors

    var body: some View {
        Text(text.uppercased())
            .font(.system(size: 10, weight: .bold, design: .monospaced))
            .padding(.horizontal, 6)
            .frame(height: 20)
            .foregroundStyle(colors.fg)
            .background(RoundedRectangle(cornerRadius: 5).fill(colors.bg))
    }
}

/// Status is a dot plus a word, never color alone.
struct StatusLabel: View {
    let word: String
    let color: Color

    var body: some View {
        HStack(spacing: 6) {
            Circle().fill(color).frame(width: 8, height: 8)
            Text(word).font(.system(size: 12)).foregroundStyle(Theme.Colors.muted)
        }
    }
}

/// 11/600 uppercase letter-spaced muted section label.
struct SectionLabel: View {
    let text: String
    var color: Color = Theme.Colors.muted

    init(_ text: String, color: Color = Theme.Colors.muted) {
        self.text = text
        self.color = color
    }

    var body: some View {
        Text(text.uppercased())
            .font(.system(size: 11, weight: .semibold))
            .tracking(0.6)
            .foregroundStyle(color)
    }
}

/// White 12-radius card with a border; content is clipped to the radius.
struct PageCard<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        content
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.Colors.surfaceCard)
            .clipShape(RoundedRectangle(cornerRadius: Radius.card))
            .overlay(RoundedRectangle(cornerRadius: Radius.card).strokeBorder(Theme.Colors.border, lineWidth: 1))
    }
}

/// Page header: title 22/700, then trailing controls (search, one strong button).
struct PageHeader<Trailing: View>: View {
    let title: String
    @ViewBuilder var trailing: Trailing

    var body: some View {
        HStack(spacing: 10) {
            Text(title).font(.system(size: 22, weight: .bold))
            Spacer(minLength: 12)
            trailing
        }
    }
}

/// Search field in the design's style: surface fill, border, 9 radius.
struct PKSearchField: View {
    let prompt: String
    @Binding var text: String
    var width: CGFloat = 260

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(Theme.Colors.muted)
            TextField(prompt, text: $text)
                .textFieldStyle(.plain)
                .font(.system(size: 13))
        }
        .padding(.horizontal, 12)
        .frame(width: width, height: 32)
        .background(RoundedRectangle(cornerRadius: 9).fill(Theme.Colors.surfaceCard))
        .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(Theme.Colors.border, lineWidth: 1))
    }
}

/// Inset stat tile: mono value over a muted caption, on the raised fill.
struct StatTile: View {
    let value: String
    let caption: String

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(value).font(.system(size: 15, weight: .bold, design: .monospaced))
            Text(caption).font(.system(size: 11)).foregroundStyle(Theme.Colors.muted)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(10)
        .background(RoundedRectangle(cornerRadius: 9).fill(Theme.Colors.surfaceField))
    }
}
