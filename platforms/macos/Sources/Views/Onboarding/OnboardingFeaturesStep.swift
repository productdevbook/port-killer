import SwiftUI

struct OnboardingFeaturesStep: View {
    private let features: [(icon: String, title: String, description: String, color: Color)] = [
        ("square.stack.3d.up", "Services", "Every listening port, grouped by project, stopped as a whole", Theme.Colors.info),
        ("xmark.circle.fill", "Quick Kill", "Terminate processes with one click", Theme.Colors.danger),
        ("star.fill", "Favorites & Watched", "Pin ports, and hear when they open or close", Theme.Colors.favorite),
        ("bolt.fill", "Automations", "Notify, kill idle servers or call a webhook, even with the app closed", Theme.Colors.statusWarning),
        ("arrow.left.arrow.right", "Routes", "Share a port through Cloudflare, Tailscale or ngrok", Theme.Colors.statusSuccess),
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("What you can do")
                .font(.system(size: 24, weight: .bold))
                .padding(.bottom, Spacing.xs)

            ForEach(features, id: \.title) { feature in
                HStack(spacing: 14) {
                    Image(systemName: feature.icon)
                        .font(.system(size: 15))
                        .foregroundStyle(feature.color)
                        .frame(width: 28, alignment: .center)

                    VStack(alignment: .leading, spacing: 2) {
                        Text(feature.title)
                            .font(.system(size: 14, weight: .semibold))
                        Text(feature.description)
                            .font(.system(size: 12))
                            .foregroundStyle(Theme.Colors.muted)
                    }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 14)
                .frame(minHeight: 54)
                .background(RoundedRectangle(cornerRadius: 10).fill(Theme.Colors.surfaceCard))
            }
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}
