import SwiftUI

struct OnboardingReadyStep: View {
    var body: some View {
        VStack(spacing: 20) {
            Spacer()

            Image(systemName: "checkmark.circle.fill")
                .font(.system(size: 56))
                .foregroundColor(Theme.Colors.statusSuccess)

            Text("You're All Set!")
                .font(.system(size: 24, weight: .bold))

            Text("PortKiller is ready to use.\nLook for the icon in your menu bar.")
                .font(.system(size: 14))
                .foregroundStyle(Theme.Colors.muted)
                .multilineTextAlignment(.center)
                .lineSpacing(4)

            HStack(spacing: Spacing.xxl) {
                tipView(icon: "menubar.arrow.up.rectangle", text: "Click the menu bar icon\nfor quick access")
                tipView(icon: "gearshape.fill", text: "Visit Settings to\ncustomize further")
            }
            .padding(.top, Spacing.md)

            Spacer()
        }
        .padding(32)
    }

    private func tipView(icon: String, text: String) -> some View {
        VStack(spacing: Spacing.md) {
            Image(systemName: icon)
                .font(.title2)
                .foregroundStyle(.secondary)
            Text(text)
                .font(.caption)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
        }
        .frame(width: 140)
    }
}
