import XCTest
@testable import LoftKit

/// The Mac list shows a permission's command in place of its reason; the reason goes above it (#1003), so a probe's
/// row says that Allow remembers the command.
final class NeedsYouReasonTests: XCTestCase {
    private func item(_ type: String, reason: String, text: String) -> NeedsYouItem {
        NeedsYouItem(id: "permission:p", type: type, urgency: 3, agent: .init(id: "a", name: "Dev"), taskId: nil, title: "Dev wants to use Probe",
                     reason: reason, text: text, createdAt: nil, ageSeconds: 0, links: [], actions: [], project: nil, pr: nil)
    }

    func testAPermissionWithACommandShowsItsReasonAboveIt() {
        let r = "Allow remembers this exact command for Dev; remove it from its Allowed commands."
        XCTAssertEqual(item("permission", reason: r, text: "$ gh pr checks 1").reasonAboveText([]), r)
    }

    /// The Mac row shows a comment or a hand-off in the reason's place too: where Approve posts it, and why there is no
    /// Approve or Run it for a text the server couldn't show whole, would otherwise never be drawn.
    func testACommentAndAHandOffShowTheirReasonAboveTheirText() {
        let cut = "Not on GitHub yet: approve to post it on octo/site#3.\nIt isn't shown here whole: open the issue to read all of it."
        XCTAssertEqual(item("comment_approval", reason: cut, text: "Fixed in the last commit…").reasonAboveText([]), cut)
        let handOff = "High risk. It changes the live site.\nIt isn't shown here whole, so it can't be run: decline it and ask for a shorter one, without keys or passwords."
        XCTAssertEqual(item("handoff", reason: handOff, text: "Deploy the site…").reasonAboveText([]), handOff)
    }

    /// A Mac that asks to be a Helper Mac (#1344): its code is the text, whole beside Allow, under what to compare it with.
    func testAHelperMacShowsItsCodeWholeUnderWhatToCompare() {
        let why = "Allow only if the Terminal on that Mac shows this code."
        var i = item("helper_mac", reason: why, text: "482 913")
        i.actions = [NeedsYouAction(kind: "approve", label: "Allow", method: "POST", path: "/api/helper-macs/asks/x", body: .object(["allow": .bool(true)]), target: nil),
                     NeedsYouAction(kind: "deny", label: "Deny", method: "POST", path: "/api/helper-macs/asks/x", body: .object(["allow": .bool(false)]), target: nil)]
        XCTAssertEqual(i.reasonAboveText([]), why)
        XCTAssertTrue(i.approvesText)
        XCTAssertEqual(i.shownActions([]).map(\.label), ["Allow", "Deny"])
    }

    func testNothingMoreWhenTheReasonIsAlreadyShownOrThereIsNone() {
        XCTAssertNil(item("permission", reason: "Waiting.", text: "").reasonAboveText([]), "no command: the reason is the row's text")
        XCTAssertNil(item("permission", reason: "", text: "$ ls").reasonAboveText([]))
        XCTAssertNil(item("review", reason: "Ready to review", text: "PR #1").reasonAboveText([]), "only what approves its text")
        let questions = PermissionRequest(id: "p", agentId: "a", source: "questions", toolName: "AskUserQuestion", input: nil, reason: nil, rule: "", status: "pending", createdAt: Date())
        XCTAssertNil(item("permission", reason: "Answer them in the chat.", text: "Which store?").reasonAboveText([questions]), "questions, as on the iPhone")
    }
}
