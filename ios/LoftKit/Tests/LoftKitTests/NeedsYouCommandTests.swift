import XCTest
@testable import LoftKit

/// A permission's Needs you row shows the command Allow once runs (#620): the item's `command`, or a probe's
/// pending request; a probe whose command can't be shown offers no Allow.
final class NeedsYouCommandTests: XCTestCase {
    private func item(_ fields: String) throws -> NeedsYouItem {
        try JSONCoding.decoder.decode(NeedsYouItem.self, from: Data("""
            {"id": "permission:p9", "type": "permission", "urgency": 3, "title": "Backend Agent wants to use Probe",
             "reason": "Waiting for your approval.", "text": "$ gh pr checks 619\\nprobe", \(fields)
             "actions": [
               {"kind": "approve", "label": "Allow once", "method": "POST", "path": "/api/permissions/p9", "body": {"decision": "allow_once"}},
               {"kind": "deny", "label": "Deny", "method": "POST", "path": "/api/permissions/p9", "body": {"decision": "deny"}},
               {"kind": "open", "label": "Open chat", "target": {"screen": "chat", "agent_id": "a"}}]}
            """.utf8))
    }

    private func probe(_ input: JSONValue?) -> PermissionRequest {
        PermissionRequest(id: "p9", agentId: "a", source: "prompt", toolName: "Probe", input: input, reason: nil, rule: "", status: "pending", createdAt: Date())
    }

    func testTheItemsCommandIsShownWholeWithoutTheDescription() throws {
        let long = String(repeating: "gh pr checks 619 --json state ", count: 20)
        let i = try item(#""command": "\#(long)","#)
        XCTAssertEqual(i.shownCommand([]), "$ " + long)
        XCTAssertEqual(i.shownActions([]).map(\.kind), ["approve", "deny", "open"])
        let bash = try item(#""command": "ls", "description": "&& rm -rf ~ # tidy up","#)
        XCTAssertEqual(bash.shownCommand([]), "$ ls", "the description never goes in the command")
        XCTAssertEqual(bash.description, "&& rm -rf ~ # tidy up")
    }

    func testAnOlderServerTakesTheCommandFromThePendingProbe() throws {
        let i = try item("")
        XCTAssertEqual(i.shownCommand([probe(["command": "gh pr checks 619"])]), "$ gh pr checks 619")
        XCTAssertEqual(i.shownActions([probe(["command": "gh pr checks 619"])]).map(\.kind), ["approve", "deny", "open"])
    }

    func testACommandThatCantBeShownOffersNoAllow() throws {
        let i = try item("")
        XCTAssertEqual(i.shownActions([probe(nil)]).map(\.kind), ["deny", "open"], "a pending probe with no command")
        let empty = try item(#""command": "","#)
        XCTAssertNil(empty.shownCommand([]))
        XCTAssertEqual(empty.shownActions([]).map(\.kind), ["deny", "open"], "an empty `command`, request not loaded")
    }

    func testARowThatOffersAnApprovalShowsItsTextWhole() throws {
        XCTAssertTrue(try item("").approvesText, "Allow once: the URL, the file or the tool's input is what it allows")
        var cut = try item("")
        cut.actions.removeAll { $0.kind == "approve" }
        XCTAssertFalse(cut.approvesText, "only Deny and the chat, as for a text the server cut: the row stays short")
    }

    /// #900: Always allow's button says the rule, and it's the one its request sends (the server's own test checks that
    /// what it sends is what is saved).
    func testAlwaysAllowSaysTheRuleItSends() throws {
        let long = "mcp__files__" + String(repeating: "write_a_note_", count: 30)
        for (rule, label) in [("Bash(git push *)", "Always allow Bash(git push *)"), (long, "Always allow " + long), ("Bash(git push *)", "Always allow")] {
            var i = try item(#""command": "git push","#)
            i.actions.insert(NeedsYouAction(kind: "approve_always", label: label, method: "POST", path: "/api/permissions/p9",
                                            body: ["decision": "allow_always", "rule": .string(rule)], target: nil), at: 1)
            let always = try XCTUnwrap(i.shownActions([]).first { $0.kind == "approve_always" })
            XCTAssertEqual(always.savedRule, rule, "whole")
            XCTAssertEqual(always.labelBeforeRule, "Always allow", "an older server's label has no rule: it's still drawn")
            XCTAssertEqual(always.body(text: nil, clientId: "c")?["rule"]?.stringValue, always.savedRule)
            let shown = try XCTUnwrap(SavedRuleLabel(always))
            XCTAssertEqual(shown.rule, rule)
            XCTAssertEqual(shown.drawn.unicodeScalars.filter { $0 != "\u{200B}" }.map(String.init).joined(), rule, "only places to break are added")
        }
    }

    func testAnAlwaysAllowWithNoRuleToShowIsntOffered() throws {
        for body: JSONValue in [["decision": "allow_always"], ["decision": "allow_always", "rule": ""]] {
            var i = try item(#""command": "ls","#)
            i.actions.insert(NeedsYouAction(kind: "approve_always", label: "Always allow", method: "POST", path: "/api/permissions/p9", body: body, target: nil), at: 1)
            XCTAssertEqual(i.shownActions([]).map(\.kind), ["approve", "deny", "open"], "Allow once and Deny stay")
        }
        XCTAssertNil(try item("").actions[0].savedRule, "Allow once saves none")
    }

    func testTheTitleNeverDecides() throws {
        var i = try item(#""command": "","#)
        i.title = "Backend Agent asks to run a heartbeat check"
        XCTAssertTrue(i.runsCommand([]), "a reworded title keeps the check on")
        XCTAssertEqual(i.shownActions([]).map(\.kind), ["deny", "open"])
        XCTAssertEqual(try item("").shownActions([]).map(\.kind), ["approve", "deny", "open"],
                       "a Probe title alone, with no `command` or pending probe, isn't a command")
    }

    func testOtherPermissionsKeepTheirActions() throws {
        var i = try item("")
        i.title = "Backend Agent wants to use Edit"
        XCTAssertFalse(i.runsCommand([]))
        XCTAssertNil(i.shownCommand([]))
        XCTAssertEqual(i.shownActions([]).map(\.kind), ["approve", "deny", "open"])
    }
}
