/**
 * AppState+Activity.swift
 * PortKiller
 *
 * pkd's activity log: ports opening and closing, kills (and who asked
 * for them) and automations that ran. Loaded on connect and after every
 * event pkd pushes.
 */

import Foundation

extension AppState {
    /// Reload the activity log from pkd; empty when it isn't running
    func refreshActivity() async {
        let client = PKDClient()
        let events = await Task.detached(priority: .utility) { () -> [PKDEvent]? in
            try? client.call("events.list", PKDEventsQuery())
        }.value
        activity = events ?? []
        activityAvailable = events != nil
    }
}
