import SwiftUI

struct PortPanel: View {
    let service: KubernetesService?
    let selectedPort: KubernetesService.ServicePort?
    @Binding var proxyEnabled: Bool
    let discoveryManager: KubernetesDiscoveryManager
    let onPortSelect: (KubernetesService.ServicePort) -> Void
    let onAdd: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Port Configuration")
                    .font(.headline)
                Spacer()
            }
            .padding(Spacing.lg)

            Divider()

            if let service = service {
                ScrollView {
                    VStack(alignment: .leading, spacing: Spacing.xl) {
                        // Port selection
                        ForEach(service.ports) { port in
                            Button {
                                onPortSelect(port)
                            } label: {
                                HStack {
                                    Image(systemName: selectedPort?.id == port.id ? "checkmark.circle.fill" : "circle")
                                        .foregroundStyle(selectedPort?.id == port.id ? .blue : .secondary)
                                    Text(port.displayName)
                                        .font(.system(.body, design: .monospaced))
                                    Spacer()
                                }
                            }
                            .buttonStyle(.plain)
                        }

                        if selectedPort != nil {
                            Divider()

                            Toggle("Enable Proxy (socat)", isOn: $proxyEnabled)

                            let localPort = discoveryManager.suggestLocalPort(for: selectedPort?.port ?? 0)
                            let proxyPort = discoveryManager.suggestProxyPort(for: localPort)

                            VStack(alignment: .leading, spacing: Spacing.xs) {
                                Text("Local: \(localPort)")
                                    .font(.caption)
                                if proxyEnabled {
                                    Text("Proxy: \(proxyPort)")
                                        .font(.caption)
                                }
                                Text("Connect to: localhost:\(proxyEnabled ? proxyPort : localPort)")
                                    .font(.caption)
                                    .foregroundStyle(Theme.Colors.statusSuccess)
                            }

                            Button("Add Connection", action: onAdd)
                                .buttonStyle(.borderedProminent)
                        }
                    }
                    .padding(Spacing.lg)
                }
            } else {
                VStack {
                    Spacer()
                    Text("Select a service")
                        .foregroundStyle(.tertiary)
                    Spacer()
                }
            }
        }
    }
}
