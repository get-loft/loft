import XCTest
@testable import LoftKit

final class PermissionRequestTests: XCTestCase {
    private func request(_ tool: String, _ input: JSONValue?, rule: String? = "") -> PermissionRequest {
        PermissionRequest(id: "p", agentId: "a", source: "prompt", toolName: tool, input: input, reason: nil, rule: rule, status: "pending", createdAt: Date())
    }

    /// The backend refuses Always allow for a probe or watch command (#620), so the card doesn't offer it.
    func testAProbeIsOnlyEverAllowedOnce() {
        XCTAssertFalse(request("Probe", ["command": "gh pr checks 619"]).canAlwaysAllow)
        XCTAssertFalse(request("Probe", ["command": "gh pr checks 619"], rule: "Probe(gh *)").canAlwaysAllow)
        XCTAssertTrue(request("Bash", ["command": "gh pr checks 619"], rule: "Bash(gh *)").canAlwaysAllow)
    }

    /// `said` holds the agent's own words under Loft's sentence (#629); an older server sends none.
    func testSaidDecodesWhenPresentAndIsNilWhenMissing() throws {
        let base = #""id":"p","agent_id":"a","source":"prompt","tool_name":"mcp__loft__set_group","reason":"Dev wants to put Dev in the group ios.","rule":"","status":"pending","created_at":"2026-12-07T20:00:00Z""#
        let with = try JSONCoding.decoder.decode(PermissionRequest.self, from: Data("{\(base),\"said\":\"It's mine now.\"}".utf8))
        XCTAssertEqual(with.reason, "Dev wants to put Dev in the group ios.")
        XCTAssertEqual(with.said, "It's mine now.")
        let without = try JSONCoding.decoder.decode(PermissionRequest.self, from: Data("{\(base)}".utf8))
        XCTAssertNil(without.said)
        let empty = try JSONCoding.decoder.decode(PermissionRequest.self, from: Data("{\(base),\"said\":\"\"}".utf8))
        XCTAssertEqual(empty.said, "")
    }

    /// The card shows every command whole, Bash included (#629): the user approves what they see, so a long command
    /// ending in `rm -rf` is never cut off above Allow once.
    func testEveryCommandShowsWhole() {
        let long = "cd ~/dev/loft && " + String(repeating: "x", count: 400) + " && rm -rf ~/dev/loft"
        for tool in ["Bash", "Kill", "Checkout", "Probe"] {
            let r = request(tool, ["command": .string(long)])
            XCTAssertTrue(r.showsWholeCommand, tool)
            XCTAssertTrue(r.summary.hasSuffix(long), tool)
        }
        XCTAssertFalse(request("Read", ["file_path": "/Users/me/notes.md"]).showsWholeCommand)
    }

    /// A kill shows Loft's list of the processes it stops under its command (#629); nothing else does.
    func testAKillListsItsProcesses() {
        let list = "4242 (Reviewer's: claude --print), 77 (Loft: loft serve)"
        XCTAssertEqual(request("Kill", ["command": "kill 4242 77", "processes": .string(list)]).killProcesses, list)
        XCTAssertNil(request("Kill", ["command": "kill 4242"]).killProcesses)
        XCTAssertNil(request("Kill", ["command": "kill 4242", "processes": ""]).killProcesses)
        XCTAssertNil(request("Bash", ["command": "ls", "processes": .string(list)]).killProcesses)
    }

    /// A probe shows its exact command, whole; other requests keep their summary.
    func testAProbeShowsItsExactCommand() {
        let long = "gh pr checks 619 --json state,name --jq '.[] | select(.state != \"SUCCESS\") | .name' && echo " + String(repeating: "x", count: 300)
        XCTAssertEqual(request("Probe", ["command": .string(long), "description": "probe"]).probeCommand, "$ " + long)
        XCTAssertNil(request("Probe", nil).probeCommand)
        XCTAssertNil(request("Bash", ["command": "ls"]).probeCommand)
    }
}
