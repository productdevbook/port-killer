import SwiftUI

struct PortForwarderTableHeader: View {
    var body: some View {
        HStack(spacing: 0) {
            Text("Status")
                .frame(width: 80, alignment: .leading)
            Text("Name")
                .frame(maxWidth: .infinity, alignment: .leading)
            Text("Service")
                .frame(maxWidth: .infinity, alignment: .leading)
            Text("Port")
                .frame(width: 80, alignment: .leading)
            Text("Actions")
                .frame(width: 80, alignment: .center)
        }
        .font(.caption.weight(.medium))
        .foregroundStyle(.secondary)
        .padding(.horizontal, Spacing.lg)
        .padding(.vertical, Spacing.sm)
        .background(Theme.Colors.surfaceWindow)
    }
}
