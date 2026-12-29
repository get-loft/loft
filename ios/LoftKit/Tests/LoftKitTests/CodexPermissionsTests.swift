import XCTest
@testable import LoftKit

/// An agent on Codex never asks for permission, whatever mode it was saved with for Claude Code: the iPhone and the Mac say so (#895).
final class CodexPermissionsTests: XCTestCase {
    private func agent(_ harness: String?, _ mode: String?) -> Agent {
        var a = Agent(id: "a", name: "Pip", status: "idle")
        a.harness = harness
        a.permissionMode = mode
        return a
    }

    func testOnCodexEveryModeButPlanOnlyRunsWithoutAsking() {
        for mode in ["auto", "default", "acceptEdits", "bypassPermissions"] {
            XCTAssertTrue(agent("codex", mode).runsWithoutAsking, mode)
        }
        XCTAssertFalse(agent("codex", "plan").runsWithoutAsking)
        XCTAssertFalse(agent("claude", "bypassPermissions").runsWithoutAsking)
        XCTAssertFalse(agent(nil, "auto").runsWithoutAsking, "an older server")
    }

    func testTheMacOffersTwoModesOnCodexAndKeepsTheSavedOne() {
        func modes(_ current: String, _ saved: String) -> [String] {
            AgentDraft.permissionModes(harness: "codex", current: current, saved: saved).map { "\($0.0)=\($0.1)" }
        }
        XCTAssertEqual(modes("acceptEdits", "acceptEdits"), ["acceptEdits=Never asks", "plan=Plan only"])
        XCTAssertEqual(modes("plan", "acceptEdits"), ["acceptEdits=Never asks", "plan=Plan only"], "picking it again gives back the agent's own")
        XCTAssertEqual(modes("plan", "plan"), ["auto=Never asks", "plan=Plan only"])
    }

    func testTheMacOffersFiveModesOnClaudeCode() {
        XCTAssertEqual(AgentDraft.permissionModes(harness: "claude", current: "auto", saved: "auto").map(\.1), ["Auto", "Ask", "Accept edits", "Plan only", "Bypass"])
        XCTAssertEqual(AgentDraft.permissionModes(harness: nil, current: "auto", saved: "auto").count, 5, "an older server")
    }
}
