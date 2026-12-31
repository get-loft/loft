import XCTest
@testable import LoftKit

/// The agent message card (#1212, web #1210): its kind mark, the ticket chip's key, and the sender's side.
final class AgentMessageTests: XCTestCase {
    private func msg(_ meta: JSONValue?, role: String = "user", kind: String = "text", id: Int64 = 7) -> ChatMessage {
        ChatMessage(id: id, agentId: "dev", runId: nil, role: role, kind: kind, content: "Please take the next ticket", meta: meta, createdAt: .now)
    }

    private func issue(_ id: String, repo: String?, number: Int?, title: String = "Saved list preview") -> HBTask {
        var t = HBTask(id: id, title: title, description: "", kind: "work", status: "ready", priority: "normal", project: "loft", agentId: nil,
                       parentId: nil, dependsOn: [], dueAt: nil, createdBy: "user", note: "", summary: "", error: "", createdAt: Date(),
                       updatedAt: Date())
        if let repo, let number { t.github = .init(repo: repo, number: number, url: "", state: "open") }
        return t
    }

    private func agent(queued: [Int64]) throws -> Agent {
        let json = #"{"id":"qa","name":"Tester","status":"running","queued_messages":["# + queued.map(String.init).joined(separator: ",") + "]}"
        return try JSONCoding.decoder.decode(Agent.self, from: Data(json.utf8))
    }

    // MARK: The mark

    func testNeedsActionFromMetaKind() {
        let m = msg(["from_agent": ["id": "lead", "name": "Lead"], "kind": "needs_action"])
        XCTAssertTrue(m.isAgentMessage)
        XCTAssertEqual(m.agentMessageMark, .needsAction)
    }

    func testFyiFromMetaFyi() {
        XCTAssertEqual(msg(["from_agent": ["id": "lead", "name": "Lead"], "fyi": true]).agentMessageMark, .fyi)
        XCTAssertEqual(AgentMessageMark.fyiNote("Dev"), "FYI: delivered without waking Dev. It reads this at the start of its next run.")
    }

    func testAnOlderMessageHasNoMark() {
        let m = msg(["from_agent": ["id": "lead", "name": "Lead"]])
        XCTAssertTrue(m.isAgentMessage)
        XCTAssertNil(m.agentMessageMark)
    }

    func testOnlyAnotherAgentsPlainMessageIsACard() {
        XCTAssertFalse(msg(["client_id": "c"]).isAgentMessage, "the user's own")
        XCTAssertFalse(msg(["from_agent": ["id": "qa", "name": "QA"], "mention_reply": true]).isAgentMessage, "a mention reply")
        XCTAssertFalse(msg(["from_agent": ["id": "qa", "name": "QA"], "task_role": "report"]).isAgentMessage, "a task report")
    }

    // MARK: The ticket chip

    func testParsesTicketKeys() {
        XCTAssertEqual(TicketKey("acme/shop#12").repo, "acme/shop")
        XCTAssertEqual(TicketKey("acme/shop#12").number, 12)
        XCTAssertEqual(TicketKey(" #12 ").number, 12)
        XCTAssertNil(TicketKey("#12").repo)
        XCTAssertEqual(TicketKey("12").number, 12)
        XCTAssertNil(TicketKey("6a0c9a52-1c3e-4b8e-9d55-0f1e2d3c4b5a").number, "a Loft issue id")
        XCTAssertNil(TicketKey("acme#12").number, "not owner/repo")
        XCTAssertNil(TicketKey("#12a").number)
        XCTAssertNil(TicketKey("+5").number, "digits only")
        XCTAssertNil(TicketKey("#-0").number, "digits only")
        XCTAssertEqual(TicketKey("acme/shop#12").githubURL?.absoluteString, "https://github.com/acme/shop/issues/12")
        XCTAssertNil(TicketKey("#12").githubURL)
    }

    func testReadsTheKeyFromMetaAsAStringOrANumber() {
        XCTAssertEqual(msg(["from_agent": ["id": "l", "name": "L"], "ticket": "acme/shop#12"]).ticketKey, "acme/shop#12")
        XCTAssertEqual(msg(["from_agent": ["id": "l", "name": "L"], "ticket": .number(12)]).ticketKey, "12")
        XCTAssertNil(msg(["from_agent": ["id": "l", "name": "L"], "ticket": ""]).ticketKey)
        XCTAssertNil(msg(["from_agent": ["id": "l", "name": "L"]]).ticketKey)
    }

    func testAHugeOrFractionalNumberIsNoKey() {
        XCTAssertNil(msg(["from_agent": ["id": "l", "name": "L"], "ticket": .number(1e20)]).ticketKey)
        XCTAssertNil(msg(["from_agent": ["id": "l", "name": "L"], "ticket": .number(-1e20)]).ticketKey)
        XCTAssertNil(msg(["from_agent": ["id": "l", "name": "L"], "ticket": .number(12.5)]).ticketKey)
    }

    func testFindsTheIssueByNumberRepoOrId() {
        let a = issue("a", repo: "acme/shop", number: 12), b = issue("b", repo: "acme/blog", number: 12), c = issue("c", repo: nil, number: nil)
        XCTAssertEqual(TicketKey("ACME/Shop#12").issue(in: [a, b, c])?.id, "a")
        XCTAssertNil(TicketKey("#12").issue(in: [a, b, c]), "a number two repos have names neither")
        XCTAssertEqual(TicketKey("#12").issue(in: [a, c])?.id, "a")
        XCTAssertEqual(TicketKey("c").issue(in: [a, b, c])?.id, "c")
        XCTAssertNil(TicketKey("acme/shop#13").issue(in: [a]))
    }

    func testTheChipsLabel() {
        let a = issue("a", repo: "acme/shop", number: 12)
        XCTAssertEqual(TicketKey("acme/shop#12").label(issue: a), "#12 Saved list preview")
        XCTAssertEqual(TicketKey("acme/shop#12").label(issue: nil), "#12")
        XCTAssertEqual(TicketKey("c").label(issue: nil), "c")
    }

    /// What VoiceOver reads after the sender (the iPhone row's label, the Mac's spoken text).
    func testSpokenMarkAndTicket() {
        let t = issue("a", repo: "acme/shop", number: 43, title: "Implement backend endpoints")
        let needs = msg(["from_agent": ["id": "be", "name": "Backend Agent"], "kind": "needs_action", "ticket": "acme/shop#43"])
        XCTAssertEqual(needs.agentMessageSpoken(tasks: [t]), ", needs action, issue #43 Implement backend endpoints")
        XCTAssertEqual(needs.agentMessageSpoken(tasks: []), ", needs action, issue #43")
        XCTAssertEqual(msg(["from_agent": ["id": "be", "name": "Backend Agent"], "fyi": true]).agentMessageSpoken(tasks: []), ", FYI")
        XCTAssertEqual(msg(["from_agent": ["id": "be", "name": "B"], "ticket": "#43", "cancelled": true]).agentMessageSpoken(tasks: []), "", "a cancelled one hides its chip")
        XCTAssertEqual(msg(["client_id": "c"]).agentMessageSpoken(tasks: []), "")
        XCTAssertEqual(needs.rowSpoken(agentName: "Orchestrator", tasks: [t]),
                       "Backend Agent, needs action, issue #43 Implement backend endpoints: Please take the next ticket")
        XCTAssertEqual(msg(["client_id": "c"]).rowSpoken(agentName: "Orchestrator", tasks: []), "You: Please take the next ticket")
        XCTAssertEqual(msg(nil, role: "assistant").rowSpoken(agentName: "Orchestrator", tasks: []), "Orchestrator: Please take the next ticket")
    }

    // MARK: The sender's side

    private func use(_ input: JSONValue, id: Int64 = 20) -> ChatMessage {
        msg(["name": "mcp__loft__message_agent", "id": "tu1", "input": input], role: "assistant", kind: "tool_use", id: id)
    }

    private func result(_ content: String, error: Bool = false) -> ChatMessage {
        ChatMessage(id: 21, agentId: "dev", runId: nil, role: "user", kind: "tool_result", content: content,
                    meta: ["tool_use_id": "tu1", "is_error": .bool(error)], createdAt: .now)
    }

    func testReadsASentMessageFromItsCall() throws {
        let call = use(["agent": "Tester", "text": "PR is up", "kind": "needs_action", "ticket": .number(12)])
        let s = try XCTUnwrap(SentAgentMessage.all(in: [call, result("Sent to Tester.")])[20])
        XCTAssertEqual(s.to, "Tester")
        XCTAssertEqual(s.text, "PR is up")
        XCTAssertEqual(s.mark, .needsAction)
        XCTAssertEqual(s.ticket, "12")
        XCTAssertEqual(s.result, "Sent to Tester.")
        XCTAssertNil(SentAgentMessage.all(in: [call])[20]?.result, "still sending")
    }

    func testAnFyisTicketIsIgnoredAndAFailedSendIsNoCard() {
        let fyi = use(["agent": "Tester", "text": "FYI", "kind": "fyi", "ticket": "#12"])
        XCTAssertNil(SentAgentMessage(use: fyi, result: nil)?.ticket)
        XCTAssertEqual(SentAgentMessage(use: fyi, result: nil)?.mark, .fyi)
        XCTAssertNil(SentAgentMessage(use: fyi, result: result("No such agent", error: true)))
        XCTAssertNil(SentAgentMessage(use: msg(["name": "Bash"], role: "assistant", kind: "tool_use"), result: nil))
    }

    func testQueuedThenDelivered() throws {
        let call = use(["agent": "Tester", "text": "Go"])
        let queued = SentAgentMessage(use: call, result: result("Queued: Tester is busy and will read it when its current run ends (message 15)."))
        XCTAssertEqual(queued?.state(in: [try agent(queued: [15])]), "Queued: Tester is busy")
        XCTAssertEqual(queued?.state(in: [try agent(queued: [])]), "Delivered")
        XCTAssertNil(SentAgentMessage(use: call, result: result("Sent to Tester."))?.state(in: [try agent(queued: [15])]))
        XCTAssertNil(SentAgentMessage(use: call, result: nil)?.state(in: []))
    }

    func testQueuedForTheTicketTheRecipientIsBuilding() throws {
        let sent = SentAgentMessage(use: use(["agent": "Dev", "text": "Go"]), result: result("Queued: Dev is building #189 and reads it after that ticket (message 15)."))
        XCTAssertEqual(sent?.state(in: [try agent(queued: [15])]), "Queued: Dev is building #189")
        XCTAssertEqual(sent?.state(in: [try agent(queued: [])]), "Delivered")
    }

    func testAMarkerRightAfterQueuedIsNoState() throws {
        let call = use(["agent": "Tester", "text": "Go"])
        let odd = SentAgentMessage(use: call, result: result("Queued: is busy and will read it when its current run ends (message 15)."))
        XCTAssertNil(odd?.state(in: [try agent(queued: [15])]))
    }

    func testFindsTheRecipientByIdOrName() throws {
        let tester = try agent(queued: [])
        XCTAssertEqual(SentAgentMessage(use: use(["agent": "qa", "text": ""]), result: nil)?.recipient(in: [tester])?.id, "qa")
        XCTAssertEqual(SentAgentMessage(use: use(["agent": "tester ", "text": ""]), result: nil)?.recipient(in: [tester])?.id, "qa")
    }
}
