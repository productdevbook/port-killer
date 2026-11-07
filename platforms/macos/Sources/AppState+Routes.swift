/**
 * AppState+Routes.swift
 * PortKiller
 *
 * pkd's routes: a local port made reachable from elsewhere (Cloudflare,
 * Tailscale, ngrok) or a cluster service brought to localhost (kubectl).
 * pkd supervises them, so they keep running with the app closed.
 */

import Foundation

extension AppState {
    /// Reload routes from pkd; empty when it isn't running
    func refreshRoutes() async {
        let client = PKDClient()
        let routes = await Task.detached(priority: .utility) { () -> [PKDRoute]? in
            try? client.call("routes.list", [String: String]())
        }.value
        // Live first, then newest
        self.routes = (routes ?? []).sorted { a, b in
            a.isActive != b.isActive ? a.isActive : a.id.localizedStandardCompare(b.id) == .orderedDescending
        }
    }

    /// - Returns: nil on success, else what went wrong
    func startRoute(_ start: PKDRouteStart) async -> String? {
        await routeCall("routes.start", start)
    }

    /// - Returns: nil on success, else what went wrong
    func stopRoute(_ id: String) async -> String? {
        await routeCall("routes.stop", PKDRouteID(id: id))
    }

    private func routeCall<P: Encodable & Sendable>(_ method: String, _ params: P) async -> String? {
        let client = PKDClient()
        let error = await Task.detached(priority: .userInitiated) { () -> String? in
            do {
                let _: PKDRoute = try client.call(method, params)
                return nil
            } catch let error as PKDError {
                return error.message
            } catch {
                return error.localizedDescription
            }
        }.value
        await refreshRoutes()
        return error
    }
}
