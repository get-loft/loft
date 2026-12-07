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

    /// A probe shows its exact command, whole; other requests keep their summary.
    func testAProbeShowsItsExactCommand() {
        let long = "gh pr checks 619 --json state,name --jq '.[] | select(.state != \"SUCCESS\") | .name' && echo " + String(repeating: "x", count: 300)
        XCTAssertEqual(request("Probe", ["command": .string(long), "description": "probe"]).probeCommand, "$ " + long)
        XCTAssertNil(request("Probe", nil).probeCommand)
        XCTAssertNil(request("Bash", ["command": "ls"]).probeCommand)
    }
}
