import SwiftUI

// MARK: - Sheets and forms

extension View {
    /// Ground background and 24pt padding for a sheet's content.
    func pkSheet(width: CGFloat? = nil, height: CGFloat? = nil) -> some View {
        self
            .padding(24)
            .frame(width: width, height: height)
            .background(Theme.Colors.surfaceWindow)
    }

    /// Text field in the design's style: surface fill, border, 8 radius, height 34.
    func pkField() -> some View {
        self
            .textFieldStyle(.plain)
            .font(.system(size: 13))
            .padding(.horizontal, 10)
            .frame(height: 34)
            .background(RoundedRectangle(cornerRadius: 8).fill(Theme.Colors.surfaceCard))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Theme.Colors.border, lineWidth: 1))
    }
}

/// Sheet title (20/700) with an optional 14/muted subtitle.
struct SheetTitle: View {
    let title: String
    var subtitle: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.system(size: 20, weight: .bold))
            if let subtitle {
                Text(subtitle)
                    .font(.system(size: 14))
                    .foregroundStyle(Theme.Colors.muted)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

/// Cancel (secondary) and the main action (primary), right-aligned, height 40.
struct SheetFooter<Extra: View>: View {
    var cancelTitle = "Cancel"
    let actionTitle: String
    var actionKind: PKButtonKind = .primary
    var actionDisabled = false
    let onCancel: () -> Void
    let onAction: () -> Void
    @ViewBuilder var leading: Extra

    var body: some View {
        HStack(spacing: 8) {
            leading
            Spacer()
            Button(cancelTitle, action: onCancel)
                .buttonStyle(.pk(.secondary, height: 40))
                .keyboardShortcut(.cancelAction)
            Button(actionTitle, action: onAction)
                .buttonStyle(.pk(actionKind, height: 40))
                .keyboardShortcut(.defaultAction)
                .disabled(actionDisabled)
        }
    }
}

extension SheetFooter where Extra == EmptyView {
    init(cancelTitle: String = "Cancel", actionTitle: String, actionKind: PKButtonKind = .primary, actionDisabled: Bool = false, onCancel: @escaping () -> Void, onAction: @escaping () -> Void) {
        self.init(cancelTitle: cancelTitle, actionTitle: actionTitle, actionKind: actionKind, actionDisabled: actionDisabled, onCancel: onCancel, onAction: onAction) { EmptyView() }
    }
}

/// Radio card: a 10-radius row with a name, a sub line and a mono signature on the right.
struct ChoiceCard: View {
    let name: String
    var sub: String?
    var signature: String?
    let selected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: selected ? "largecircle.fill.circle" : "circle")
                    .font(.system(size: 15))
                    .foregroundStyle(selected ? Theme.Colors.brand : Theme.Colors.muted)
                VStack(alignment: .leading, spacing: 2) {
                    Text(name).font(.system(size: 14, weight: .semibold))
                    if let sub {
                        Text(sub).font(.system(size: 12)).foregroundStyle(Theme.Colors.muted)
                    }
                }
                Spacer()
                if let signature {
                    Text(signature)
                        .font(.system(size: 11, weight: .medium, design: .monospaced))
                        .foregroundStyle(Theme.Colors.muted)
                }
            }
            .padding(.horizontal, 14)
            .frame(minHeight: 56)
            .background(RoundedRectangle(cornerRadius: 10).fill(selected ? Theme.Colors.rowAccent : Theme.Colors.surfaceCard))
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(selected ? Theme.Colors.brand : Theme.Colors.border, lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

/// Notice row: a mark and text on a tinted fill (warning red or neutral).
struct NoticeRow: View {
    let mark: String
    let text: String
    var warning = false

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Text(mark).font(.system(size: 13, weight: .bold, design: .monospaced))
            Text(text).font(.system(size: 13)).fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .foregroundStyle(warning ? Theme.Colors.dangerText : Theme.Colors.chipLocal.fg)
        .background(RoundedRectangle(cornerRadius: 9).fill(warning ? Theme.Colors.dangerFill : Theme.Colors.surfaceField))
    }
}

/// A form block: a mono WHEN / IF / THEN style label over a card holding fields.
struct FormBlock<Content: View>: View {
    let label: String
    var color: Color = Theme.Colors.muted
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(label.uppercased())
                .font(.system(size: 11, weight: .bold, design: .monospaced))
                .tracking(0.9)
                .foregroundStyle(color)
            content
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.Colors.surfaceCard)
        .clipShape(RoundedRectangle(cornerRadius: Radius.card))
        .overlay(RoundedRectangle(cornerRadius: Radius.card).strokeBorder(Theme.Colors.border, lineWidth: 1))
    }
}
