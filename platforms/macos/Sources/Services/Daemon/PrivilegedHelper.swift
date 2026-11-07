/**
 * PrivilegedHelper.swift
 * PortKiller
 *
 * The optional root helper (`pk helper install`): with it, pkd names the
 * owners of root's and other users' sockets instead of showing them
 * without a process. Installing asks for an administrator password once,
 * through the system prompt.
 */

import Foundation

nonisolated enum PrivilegedHelper {
    static let unitPath = "/Library/LaunchDaemons/com.portkiller.helper.plist"

    static var isInstalled: Bool {
        FileManager.default.fileExists(atPath: unitPath)
    }

    /// Run `pk helper install|uninstall` as root behind the system's
    /// administrator prompt. Nil on success, else what went wrong
    /// ("cancelled" when the person dismissed the prompt).
    static func run(install: Bool) async -> String? {
        guard let pk = DaemonSync.pk else { return "The helper ships with the app bundle" }
        let command = "\(shellQuoted(pk.path)) helper \(install ? "install" : "uninstall")"
        let script = "do shell script \"\(command.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\""))\" with administrator privileges"
        return await Task.detached(priority: .userInitiated) { () -> String? in
            var error: NSDictionary?
            NSAppleScript(source: script)?.executeAndReturnError(&error)
            guard let error else { return nil }
            if (error[NSAppleScript.errorNumber] as? Int) == -128 { return "cancelled" }
            return error[NSAppleScript.errorMessage] as? String ?? "failed"
        }.value
    }

    private static func shellQuoted(_ s: String) -> String {
        "'" + s.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
