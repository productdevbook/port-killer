/**
 * AppState+Automations.swift
 * PortKiller
 *
 * pkd's automations, read and written whole (`rules.list` / `rules.set`);
 * pkd saves them to config.toml and runs them with the app closed.
 */

import Foundation

extension AppState {
    /// Reload rules from pkd; empty when it isn't running
    func refreshRules() async {
        let client = PKDClient()
        let rules = await Task.detached(priority: .utility) { () -> [PKDRule]? in
            try? client.call("rules.list", [String: String]())
        }.value
        self.rules = rules ?? []
    }

    /// Replace every rule
    /// - Returns: nil on success, else what went wrong
    func saveRules(_ rules: [PKDRule]) async -> String? {
        let client = PKDClient()
        let result = await Task.detached(priority: .userInitiated) { () -> Result<[PKDRule], PKDError> in
            do {
                return .success(try client.call("rules.set", rules))
            } catch let error as PKDError {
                return .failure(error)
            } catch {
                return .failure(.io(error.localizedDescription))
            }
        }.value
        switch result {
        case .success(let saved):
            self.rules = saved
            return nil
        case .failure(let error):
            await refreshRules()
            return error.message
        }
    }
}
