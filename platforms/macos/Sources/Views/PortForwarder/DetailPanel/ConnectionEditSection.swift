import SwiftUI
import Defaults

struct ConnectionEditSection: View {
    @Environment(AppState.self) private var appState
    let connection: PortForwardConnectionState
    @Binding var isExpanded: Bool

    @State private var name: String = ""
    @State private var namespace: String = ""
    @State private var service: String = ""
    @State private var localPort: String = ""
    @State private var remotePort: String = ""
    @State private var proxyPort: String = ""
    @State private var proxyEnabled: Bool = false
    @State private var autoReconnect: Bool = true
    @State private var isEnabled: Bool = true
    @State private var useDirectExec: Bool = true
    @State private var notifyOnConnect: Bool = true
    @State private var notifyOnDisconnect: Bool = true
    @State private var kubeContext: String = ""
    @State private var kubeconfigPath: String = ""

    // Kubernetes discovery
    @State private var namespaces: [KubernetesNamespace] = []
    @State private var services: [KubernetesService] = []
    @State private var isLoadingNamespaces = false
    @State private var isLoadingServices = false
    @State private var showNamespacePicker = false
    @State private var showServicePicker = false

    var body: some View {
        VStack(spacing: 0) {
            header

            if isExpanded {
                VStack(spacing: Spacing.xl) {
                    ConnectionInfoSection(
                        name: $name,
                        namespace: $namespace,
                        service: $service,
                        remotePort: $remotePort,
                        kubeContext: $kubeContext,
                        kubeconfigPath: $kubeconfigPath,
                        processManager: appState.portForwardManager.processManager,
                        namespaces: namespaces,
                        services: services,
                        isLoadingNamespaces: isLoadingNamespaces,
                        isLoadingServices: isLoadingServices,
                        showNamespacePicker: $showNamespacePicker,
                        showServicePicker: $showServicePicker,
                        onLoadNamespaces: loadNamespaces,
                        onLoadServices: loadServices,
                        onTargetChanged: reloadDiscovery
                    )

                    Divider()

                    PortMappingSection(
                        localPort: $localPort,
                        remotePort: $remotePort,
                        proxyPort: $proxyPort,
                        proxyEnabled: proxyEnabled
                    )

                    Divider()

                    OptionsSection(
                        proxyEnabled: $proxyEnabled,
                        useDirectExec: $useDirectExec,
                        autoReconnect: $autoReconnect,
                        isEnabled: $isEnabled,
                        notifyOnConnect: $notifyOnConnect,
                        notifyOnDisconnect: $notifyOnDisconnect
                    )
                }
                .padding(Spacing.xl)
                .transition(.opacity.combined(with: .move(edge: .top)))
            }
        }
        .animation(.easeInOut(duration: 0.2), value: isExpanded)
        .onAppear {
            loadFromConnection()
            loadNamespaces()
            if !connection.config.namespace.isEmpty {
                loadServices(for: connection.config.namespace)
            }
        }
        .onChange(of: connection.id) { loadFromConnection() }
        .onChange(of: isExpanded) { _, expanded in
            if expanded && namespaces.isEmpty {
                loadNamespaces()
            }
        }
        .onChange(of: name) { saveToConnection() }
        .onChange(of: namespace) { saveToConnection() }
        .onChange(of: service) { saveToConnection() }
        .onChange(of: localPort) { saveToConnection() }
        .onChange(of: remotePort) { saveToConnection() }
        .onChange(of: proxyPort) { saveToConnection() }
        .onChange(of: proxyEnabled) { saveToConnection() }
        .onChange(of: autoReconnect) { saveToConnection() }
        .onChange(of: isEnabled) { saveToConnection() }
        .onChange(of: useDirectExec) { saveToConnection() }
        .onChange(of: notifyOnConnect) { saveToConnection() }
        .onChange(of: notifyOnDisconnect) { saveToConnection() }
        .onChange(of: kubeContext) {
            saveToConnection()
            reloadDiscovery()
        }
        .onChange(of: kubeconfigPath) { saveToConnection() }
    }

    // MARK: - Header

    private var header: some View {
        HStack {
            Button {
                withAnimation { isExpanded.toggle() }
            } label: {
                HStack(spacing: Spacing.sm) {
                    Image(systemName: "chevron.right")
                        .rotationEffect(.degrees(isExpanded ? 90 : 0))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                    Text("Configuration")
                        .font(.headline)
                }
            }
            .buttonStyle(.plain)

            Spacer()

            statusBadge
        }
        .padding(.horizontal, Spacing.xl)
        .padding(.vertical, 10)
    }

    private var statusBadge: some View {
        HStack(spacing: 5) {
            StatusDot(color: statusColor)
            Text(statusText)
                .font(.caption.weight(.medium))
        }
        .foregroundStyle(statusColor)
        .padding(.horizontal, Spacing.md)
        .padding(.vertical, Spacing.xs)
        .background(statusColor.opacity(0.1), in: Capsule())
    }

    // MARK: - Kubernetes Loading

    private var kubectlTarget: KubectlTarget {
        KubectlTarget(context: kubeContext, kubeconfigPath: kubeconfigPath)
    }

    /// Reloads namespaces and services after the context or kubeconfig changed.
    private func reloadDiscovery() {
        loadNamespaces()
        if !namespace.isEmpty {
            loadServices(for: namespace)
        }
    }

    private func loadNamespaces() {
        isLoadingNamespaces = true
        Task {
            do {
                let fetchedNamespaces = try await appState.portForwardManager.processManager.fetchNamespaces(target: kubectlTarget)
                await MainActor.run {
                    // Merge with manual namespaces
                    let customNamespaceNames = Defaults[.customNamespaces]
                    let customNamespaces = customNamespaceNames.map { KubernetesNamespace(name: $0, isCustom: true) }

                    // Combine and remove duplicates (prefer auto-fetched over manual)
                    var combinedNamespaces = fetchedNamespaces
                    for customNS in customNamespaces {
                        if !combinedNamespaces.contains(where: { $0.name == customNS.name }) {
                            combinedNamespaces.append(customNS)
                        }
                    }

                    namespaces = combinedNamespaces.sorted { $0.name < $1.name }
                    isLoadingNamespaces = false
                }
            } catch {
                await MainActor.run {
                    // On error, fall back to manual namespaces only
                    let customNamespaceNames = Defaults[.customNamespaces]
                    if !customNamespaceNames.isEmpty {
                        namespaces = customNamespaceNames.map { KubernetesNamespace(name: $0, isCustom: true) }
                            .sorted { $0.name < $1.name }
                    }
                    isLoadingNamespaces = false
                }
            }
        }
    }

    private func loadServices(for ns: String) {
        isLoadingServices = true
        services = []
        Task {
            do {
                let result = try await appState.portForwardManager.processManager.fetchServices(namespace: ns, target: kubectlTarget)
                await MainActor.run {
                    services = result
                    isLoadingServices = false
                }
            } catch {
                await MainActor.run {
                    isLoadingServices = false
                }
            }
        }
    }

    // MARK: - Status

    private var statusColor: Color {
        if connection.portForwardStatus == .error || connection.proxyStatus == .error {
            return .red
        } else if connection.isFullyConnected {
            return .green
        } else if connection.portForwardStatus == .connecting || connection.proxyStatus == .connecting {
            return .orange
        }
        return .gray
    }

    private var statusText: String {
        if connection.portForwardStatus == .error || connection.proxyStatus == .error {
            return "Error"
        } else if connection.isFullyConnected {
            return "Connected"
        } else if connection.portForwardStatus == .connecting || connection.proxyStatus == .connecting {
            return "Connecting"
        }
        return "Stopped"
    }

    // MARK: - Persistence

    private func loadFromConnection() {
        name = connection.config.name
        namespace = connection.config.namespace
        service = connection.config.service
        localPort = String(connection.config.localPort)
        remotePort = String(connection.config.remotePort)
        proxyEnabled = connection.config.proxyPort != nil
        proxyPort = connection.config.proxyPort.map { String($0) } ?? ""
        autoReconnect = connection.config.autoReconnect
        isEnabled = connection.config.isEnabled
        useDirectExec = connection.config.useDirectExec
        notifyOnConnect = connection.config.notifyOnConnect
        notifyOnDisconnect = connection.config.notifyOnDisconnect
        kubeContext = connection.config.kubeContext ?? ""
        kubeconfigPath = connection.config.kubeconfigPath ?? ""
    }

    private func saveToConnection() {
        let newConfig = PortForwardConnectionConfig(
            id: connection.id,
            name: name,
            namespace: namespace,
            service: service,
            localPort: Int(localPort) ?? connection.config.localPort,
            remotePort: Int(remotePort) ?? connection.config.remotePort,
            proxyPort: proxyEnabled ? Int(proxyPort) : nil,
            isEnabled: isEnabled,
            autoReconnect: autoReconnect,
            useDirectExec: useDirectExec,
            notifyOnConnect: notifyOnConnect,
            notifyOnDisconnect: notifyOnDisconnect,
            kubeContext: kubeContext.isEmpty ? nil : kubeContext,
            kubeconfigPath: kubeconfigPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : kubeconfigPath
        )
        appState.portForwardManager.updateConnection(newConfig)
    }
}
