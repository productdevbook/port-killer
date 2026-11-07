import Foundation
import Testing
@testable import PortKiller

/// pkd's rules round trip through the app unchanged, and the editor
/// builds only valid ones.
struct AutomationTests {
    static let rules = #"""
    [{"id": "v3-watch-3000-opened", "name": "Watch :3000 (opened)", "enabled": true, "when": {"on": "opened"}, "if": [{"type": "port", "from": 3000, "to": 3000}], "then": [{"do": "notify", "message": "Port 3000 is now in use"}]},
     {"id": "idle", "name": "Stop idle dev servers", "enabled": false, "when": {"on": "every", "minutes": 10}, "if": [{"type": "runtime", "runtime": "node"}, {"type": "idle_for", "minutes": 60}, {"type": "memory_over", "megabytes": 500}], "then": [{"do": "kill", "mode": "graceful"}, {"do": "webhook", "url": "https://hooks.example.com/pk"}, {"do": "stop_routes"}]}]
    """#

    static func decode() throws -> [PKDRule] {
        try PKDClient.decoder.decode([PKDRule].self, from: Data(rules.utf8))
    }

    @Test("Decodes every kind of trigger, condition and action")
    func decodes() throws {
        let rules = try Self.decode()
        #expect(rules[0].isFromAppSettings)
        #expect(rules[0].summary == "When a port opens · port 3000 → notify")
        #expect(rules[1].when == .every(minutes: 10))
        #expect(rules[1].conditions.contains(.runtime("node")))
        #expect(rules[1].then == [.kill(force: false), .webhook(url: "https://hooks.example.com/pk"), .stopRoutes])
        #expect(!rules[1].enabled)
    }

    @Test("Encodes back to what pkd sent")
    func roundTrips() throws {
        let rules = try Self.decode()
        let again = try PKDClient.decoder.decode([PKDRule].self, from: JSONEncoder().encode(rules))
        #expect(again == rules)
        let json = try JSONSerialization.jsonObject(with: JSONEncoder().encode(rules[1])) as? [String: Any]
        #expect((json?["if"] as? [[String: Any]])?[1]["type"] as? String == "idle_for")
        #expect((json?["when"] as? [String: Any])?["on"] as? String == "every")
    }

    @Test("The editor keeps a rule as it was")
    func editorKeepsRule() throws {
        let rule = try Self.decode()[1]
        let edited = try #require(RuleEditor.Draft(rule).rule)
        #expect(Set(edited.conditions.map(\.summary)) == Set(rule.conditions.map(\.summary)))
        #expect(edited.then == rule.then)
        #expect(edited.when == rule.when)
        #expect(edited.enabled == rule.enabled)
    }

    @Test("The editor refuses what pkd would")
    func editorValidates() {
        var draft = RuleEditor.Draft(PKDRule(id: "a", name: "", when: .opened, then: [.notify(message: nil)]))
        #expect(draft.rule == nil)
        draft.name = "Watch"
        draft.ports = "4000-3000"
        #expect(draft.rule == nil)
        draft.ports = "3000-3999"
        #expect(draft.rule?.conditions == [.port(from: 3000, to: 3999)])
        draft.notify = false
        #expect(draft.problem == "Pick at least one thing to do")
        draft.webhook = "ftp://x"
        #expect(draft.rule == nil)
        draft.webhook = "https://x.dev/hook"
        #expect(draft.rule?.then == [.webhook(url: "https://x.dev/hook")])
    }

    /// Replaces pkd's rules, so it would race the alert test: run alone
    /// with `PKD_TEST_RULES=1`
    @Test("pkd stores what the app sends", .enabled(if: ProcessInfo.processInfo.environment["PKD_TEST_RULES"] != nil))
    func live() throws {
        let client = PKDClient(socketPath: ProcessInfo.processInfo.environment["PKD_TEST_SOCKET"]!)
        let before: [PKDRule] = try client.call("rules.list", [String: String]())
        defer { let _: [PKDRule]? = try? client.call("rules.set", before) }

        let rules = try Self.decode()
        let saved: [PKDRule] = try client.call("rules.set", rules)
        #expect(saved == rules)
        let listed: [PKDRule] = try client.call("rules.list", [String: String]())
        #expect(listed == rules)
    }
}
