/**
 * AppState+Services.swift
 * PortKiller
 *
 * pkd's services view: each running thing with its ports, grouped by the
 * project it belongs to, stopped as a whole (process tree or container).
 */

import Foundation

extension AppState {
    /// Reload services from pkd; empty when it isn't running
    func refreshServices() async {
        let client = PKDClient()
        let inventory = await Task.detached(priority: .utility) { () -> PKDInventory? in
            try? client.call("services.list", [String: String]())
        }.value
        services = inventory ?? .empty
    }

    /// Stop one service, or every service of a project, through pkd
    /// - Returns: nil on success, else what went wrong
    @discardableResult
    func stop(_ params: PKDKillParams) async -> String? {
        var client = PKDClient()
        client.timeout = 15
        let result = await Task.detached(priority: .userInitiated) { () -> Result<PKDKillOutcome, PKDError> in
            do {
                return .success(try client.call("kill", params))
            } catch let error as PKDError {
                return .failure(error)
            } catch {
                return .failure(.io(error.localizedDescription))
            }
        }.value
        await refreshServices()
        await refresh()
        switch result {
        case .success(let outcome):
            return outcome.failed.first?.error
        case .failure(let error):
            return error.message
        }
    }
}
