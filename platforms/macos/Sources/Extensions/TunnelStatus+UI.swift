/**
 * TunnelStatus+UI.swift
 * PortKiller
 *
 * UI helpers (status colors, URL formatting) for tunnel status enums.
 * Kept out of the model layer so the models stay Foundation-only.
 */

import SwiftUI

extension CloudflareTunnelStatus {
    /// Color used for the status indicator dot.
    var color: Color {
        switch self {
        case .idle: Theme.Colors.statusIdle
        case .starting: Theme.Colors.statusWarning
        case .active: Theme.Colors.statusSuccess
        case .stopping: Theme.Colors.statusWarning
        case .error: Theme.Colors.statusError
        }
    }
}

extension NamedTunnelStatus {
    /// Color used for the status indicator dot.
    var color: Color {
        switch self {
        case .stopped: Theme.Colors.statusIdle
        case .starting: Theme.Colors.statusWarning
        case .running: Theme.Colors.statusSuccess
        case .stopping: Theme.Colors.statusWarning
        case .error: Theme.Colors.statusError
        }
    }
}

extension String {
    /// Strips the `https://` scheme for compact tunnel-URL display.
    var shortenedTunnelURL: String {
        replacingOccurrences(of: "https://", with: "")
    }
}
