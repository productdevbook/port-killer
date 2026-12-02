import SwiftUI
import Defaults

struct OnboardingView: View {
    @Environment(\.dismiss) private var dismiss
    @State private var currentStep = 0

    private let totalSteps = 4

    var body: some View {
        VStack(spacing: 0) {
            Group {
                switch currentStep {
                case 0: OnboardingWelcomeStep()
                case 1: OnboardingFeaturesStep()
                case 2: OnboardingSetupStep()
                case 3: OnboardingReadyStep()
                default: EmptyView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            HStack(spacing: 10) {
                HStack(spacing: Spacing.sm) {
                    ForEach(0..<totalSteps, id: \.self) { step in
                        Circle()
                            .fill(step == currentStep ? Theme.Colors.brand : Theme.Colors.border)
                            .frame(width: 7, height: 7)
                    }
                }

                Spacer()

                if currentStep > 0 {
                    Button("Back") {
                        withAnimation(.easeInOut(duration: 0.2)) { currentStep -= 1 }
                    }
                    .buttonStyle(.pk(.secondary, height: 40))
                }

                if currentStep < totalSteps - 1 {
                    Button("Skip") { completeOnboarding() }
                        .buttonStyle(.pk(.secondary, height: 40))

                    Button("Next") {
                        withAnimation(.easeInOut(duration: 0.2)) { currentStep += 1 }
                    }
                    .buttonStyle(.pk(.primary, height: 40))
                } else {
                    Button("Start") { completeOnboarding() }
                        .buttonStyle(.pk(.primary, height: 40))
                }
            }
            .padding(.horizontal, 32)
            .padding(.vertical, 20)
        }
        .frame(width: 560, height: 480)
        .background(Theme.Colors.surfaceWindow)
    }

    private func completeOnboarding() {
        Defaults[.hasCompletedOnboarding] = true
        dismiss()
    }
}
