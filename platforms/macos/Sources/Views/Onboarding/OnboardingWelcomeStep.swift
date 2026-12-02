import SwiftUI

struct OnboardingWelcomeStep: View {
    var body: some View {
        VStack(spacing: 20) {
            Spacer()

            // The app's plug mark, in the design's outlined tile
            Image(systemName: "powerplug.fill")
                .font(.system(size: 30, weight: .semibold))
                .foregroundStyle(Theme.Colors.brand)
                .frame(width: 64, height: 64)
                .background(RoundedRectangle(cornerRadius: 16).fill(Theme.Colors.surfaceCard))
                .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Theme.Colors.brand, lineWidth: 2))

            VStack(spacing: 8) {
                Text("Welcome to PortKiller")
                    .font(.system(size: 24, weight: .bold))

                Text("Find and stop what is listening on any port.\nManage your dev servers, databases and routes.")
                    .font(.system(size: 14))
                    .foregroundStyle(Theme.Colors.muted)
                    .multilineTextAlignment(.center)
                    .lineSpacing(4)
            }

            Spacer()
        }
        .padding(32)
    }
}
