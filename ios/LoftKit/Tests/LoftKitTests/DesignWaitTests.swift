import XCTest
@testable import LoftKit

/// #1126, #684: a Delivery whose tickets wait for the design (`design_wait`) says so on the iPhone and Mac cards, worded
/// like the web's DesignWait.tsx, with UI grill and Skip design, before and after Start delivery.
final class DesignWaitTests: XCTestCase {
    private func delivery(_ json: String) throws -> IssueDelivery {
        try JSONCoding.decoder.decode(IssueDelivery.self, from: Data(json.utf8))
    }

    private let iris = IssueDelivery.DesignWait.Designer(agentId: "d1", agentName: "Iris")

    func testARunningDeliveryNamesTheTicketsWaitingForTheDesign() throws {
        let d = try delivery(#"""
        {"state":"running","started":true,"agent_id":null,"agent_name":null,"pr":null,"state_line":{"tone":"running","text":"Running."},
         "design_wait":{"tickets":["#41"],"numbers":[41],"holds":false,"designer":{"agent_id":"d1","agent_name":"Iris"}}}
        """#)
        XCTAssertEqual(d.designWait?.designer?.agentName, "Iris")
        XCTAssertEqual(d.designWait?.numbers, [41])
        XCTAssertEqual(d.designWaitLine, "#41 waits for your design approval.", "only who waits: the buttons say what comes next")
        XCTAssertNil(d.designHolds, "another ticket is in play: the line stays Running. and the wait shows under it")
        XCTAssertEqual(d.progressLine(issue: 41), "Started. #41 closes when the PR merges.", "no agent is on it yet, but none is gone")
    }

    /// The wait is all that holds it: the card says "Needs you" in the warn tone, with who waits and the buttons under it.
    func testWhenOnlyTheDesignHoldsItTheCardSaysNeedsYou() throws {
        let d = try delivery(#"""
        {"state":"running","started":true,"agent_id":null,"agent_name":null,"pr":976,"state_line":{"tone":"needs_you","text":"Needs you: #971 waits for your design approval"},
         "design_wait":{"tickets":["#971"],"numbers":[971],"holds":true,"designer":{"agent_id":"d1","agent_name":"Iris"}}}
        """#)
        let w = try XCTUnwrap(d.designHolds)
        XCTAssertEqual(w.reason(started: true), "#971 waits for your design approval")
        XCTAssertEqual(d.line?.tone, .needsYou)
        let planned = try delivery(##"{"state":"planned","started":false,"agent_id":null,"agent_name":null,"pr":null,"design_wait":{"tickets":["#41"],"holds":true}}"##)
        XCTAssertNil(planned.designHolds, "before Start delivery the wait is a line above it")
    }

    /// #687: with no Designer in the team the Delivery starts, and the wait the server sends says so, with who to ask for
    /// one in place of UI grill; held only by it, the card says Needs you with that reason.
    func testWithNoDesignerTheWaitAsksTheSetupAgentForOne() throws {
        let d = try delivery(#"""
        {"state":"running","started":true,"agent_id":null,"agent_name":null,"pr":976,"state_line":{"tone":"needs_you","text":"Needs you: #971 waits for your design approval, and the team has no Designer"},
         "design_wait":{"tickets":["#971"],"numbers":[971],"holds":true,"designer":null,"no_designer":true,
                        "setup":{"agent_id":"loft","agent_name":"lofty","message":"Set up a Designer for the meuez project"}}}
        """#)
        let w = try XCTUnwrap(d.designHolds)
        XCTAssertEqual(w.reason(started: true), "#971 waits for your design approval, and the team has no Designer")
        let lofty = IssueDelivery.DesignWait.Setup(agentId: "loft", agentName: "lofty", message: "Set up a Designer for the meuez project")
        XCTAssertEqual(w.offer(spec: 970, grillSent: nil, setupSent: false), .askSetup(lofty))
        XCTAssertEqual(w.offer(spec: 970, grillSent: nil, setupSent: true), .setupSent(lofty))
        let planned = try delivery(##"{"state":"planned","started":false,"agent_id":null,"agent_name":null,"pr":null,"spec":true,"design_wait":{"tickets":["#971"],"designer":null,"no_designer":true,"setup":{"agent_id":"loft","agent_name":"lofty","message":"m"}}}"##)
        XCTAssertEqual(planned.designWaitLine, "1 ticket waits for your design approval, and the team has no Designer.")
    }

    func testBeforeStartItCountsThemAndAfterItNamesThem() {
        let two = IssueDelivery.DesignWait(tickets: ["#41", "#42"])
        XCTAssertEqual(two.text(started: false), "2 tickets wait for your design approval.")
        XCTAssertEqual(IssueDelivery.DesignWait(tickets: ["#41"]).text(started: false), "1 ticket waits for your design approval.")
        XCTAssertEqual(IssueDelivery.DesignWait(tickets: ["#41", "#42", "#43"]).text(started: true), "#41, #42 and #43 wait for your design approval.")
        XCTAssertEqual(IssueDelivery.DesignWait(tickets: ["“Fix. Then ship”"]).text(started: true), "“Fix. Then ship” waits for your design approval.")
    }

    func testNothingWaitsWithoutIt() throws {
        let d = try delivery(#"{"state":"running","started":true,"agent_id":null,"agent_name":null,"pr":7}"#)
        XCTAssertNil(d.designWaitLine, "no design_wait, or an older backend")
        XCTAssertNil(d.designHolds)
        XCTAssertEqual(d.progressLine(issue: 41), "Started on PR #7; the agent building it is gone. #41 closes when the PR merges.")
    }

    /// Before the start, a standalone ticket's own card says "This ticket", like the web.
    func testAStandaloneTicketsCardSaysThisTicketBeforeItStarts() throws {
        let planned = try delivery(##"{"state":"planned","started":false,"agent_id":null,"agent_name":null,"pr":null,"design_wait":{"tickets":["#41"],"designer":null}}"##)
        XCTAssertEqual(planned.designWaitLine, "This ticket waits for your design approval.")
        let spec = try delivery(##"{"state":"planned","started":false,"agent_id":null,"agent_name":null,"pr":null,"spec":true,"design_wait":{"tickets":["#41"],"designer":null}}"##)
        XCTAssertEqual(spec.designWaitLine, "1 ticket waits for your design approval.")
    }

    /// UI grill on the Designer until it started (then its link), none in a plan kept in Loft; with no Designer in the
    /// team, asking the setup agent for one in its place, and the text says the team has none.
    func testTheButtonBesideSkipDesign() {
        let w = IssueDelivery.DesignWait(tickets: ["#971"], designer: iris)
        XCTAssertEqual(w.offer(spec: 970, grillSent: nil, setupSent: false), .grill(iris))
        XCTAssertEqual(w.offer(spec: 970, grillSent: iris, setupSent: false), .grillStarted(iris))
        XCTAssertNil(w.offer(spec: nil, grillSent: nil, setupSent: false), "a plan kept in Loft has no `/grill-ui #N`")
        let started = IssueDelivery.DesignWait(tickets: ["#971"])
        XCTAssertNil(started.offer(spec: 970, grillSent: nil, setupSent: false), "its UI grill already started")
        XCTAssertEqual(started.offer(spec: 970, grillSent: iris, setupSent: false), .grillStarted(iris),
                       "the server names no Designer once the grill started: the link keeps the one tapped")
        XCTAssertEqual(IssueDelivery.DesignWait.busy(iris), "Iris is in another grill: press UI grill again once it ends.")

        let lofty = IssueDelivery.DesignWait.Setup(agentId: "loft", agentName: "lofty", message: "Set up a Designer")
        let none = IssueDelivery.DesignWait(tickets: ["#971"], noDesigner: true, setup: lofty)
        XCTAssertEqual(none.offer(spec: 970, grillSent: nil, setupSent: false), .askSetup(lofty))
        XCTAssertEqual(none.offer(spec: 970, grillSent: nil, setupSent: true), .setupSent(lofty))
        XCTAssertEqual(none.text(started: true), "#971 waits for your design approval, and the team has no Designer.")
        XCTAssertEqual(none.text(started: false), "1 ticket waits for your design approval, and the team has no Designer.")
    }

    /// A spec's ticket's own page finds its wait, named as the server names it, to skip only that ticket. A GitHub spec's
    /// tickets come with `"id": ""`: matched by their number.
    func testASpecsTicketFindsItsOwnWait() throws {
        var spec = DeliverySummary(state: "running", agentName: nil, repo: "octo/meuez", spec: 970, specId: nil, local: false, current: nil,
                                   tickets: [.init(number: 971, title: "Due date", state: "open", id: ""), .init(number: 972, title: "API", state: "started", id: "")])
        spec.designWait = .init(tickets: ["#971"], numbers: [971], designer: iris)
        let index = SpecViews.index([spec])
        var t = HBTask(id: "x", title: "Due date", description: "", kind: "work", status: "ready", priority: "normal", project: "meuez", agentId: nil,
                       parentId: "s", dependsOn: [], dueAt: nil, createdBy: "user", note: "", summary: "", error: "", createdAt: Date(), updatedAt: Date(),
                       startedAt: nil, completedAt: nil)
        t.github = .init(repo: "octo/meuez", number: 971, url: "https://github.com/octo/meuez/issues/971", state: "open")
        let found = try XCTUnwrap(SpecViews.ticketDesignWait(t, in: index))
        XCTAssertEqual(found.number, 971)
        XCTAssertEqual(found.wait.tickets, ["#971"])
        XCTAssertEqual(found.wait.text(started: false, standalone: true), "This ticket waits for your design approval.")
        t.github?.number = 972
        XCTAssertNil(SpecViews.ticketDesignWait(t, in: index), "#972 is being built")
        XCTAssertNil(IssueDelivery.DesignWait(tickets: ["#971"]).only(971), "an older backend doesn't say which wait")
    }

    /// The end card's started line names who waits for the design, like the web's EndCard (#1125).
    func testTheEndCardsStartedLineSaysWhoWaitsForTheDesign() throws {
        let s = try JSONCoding.decoder.decode(EndCard.Delivery.Started.self, from: Data(#"""
        {"ticket":0,"title":"","agent_id":"lead","agent_name":"Lead","at":"2026-12-09T10:00:00Z","design":["#41","#42"]}
        """#.utf8))
        XCTAssertEqual(s.label(local: false), "Delivery started · #41 and #42 wait for your design approval")
        var lead = s
        lead.design = nil
        XCTAssertEqual(lead.label(local: false), "Delivery started · Lead hands out the tickets")
    }

    /// Skip design in the app frees the ticket, as on the web: one ticket from its own page, the rest from the spec's card,
    /// and a refusal once nothing waits, with the cards reading where it stands.
    @MainActor
    func testSkipDesignFreesTheTicketsAndARefusalSaysWhy() async throws {
        let api = FixtureAPI()
        var spec = DeliverySummary(state: "running", agentName: nil, repo: "octo/loft", spec: 42, specId: nil, local: false, current: nil,
                                   tickets: [.init(number: 44, title: "iOS screen", state: "open"), .init(number: 45, title: "Docs", state: "open")])
        spec.designWait = .init(tickets: ["#44", "#45"], numbers: [44, 45], holds: true, designer: iris)
        api.addDelivery(spec)
        let store = LoftStore(api: api, cache: SnapshotStore(url: FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)))
        store.activate()
        for _ in 0..<50 where !store.canWrite || !store.supportsTasks { try await Task.sleep(for: .milliseconds(100)) }
        XCTAssertTrue(store.canWrite)

        try await store.skipDesign(repo: "octo/loft", spec: 42, ticket: 44)
        XCTAssertEqual(store.deliverySummaries["octo/loft#42"]?.designWait?.tickets, ["#45"], "only #44 was skipped")

        // The spec's own page (t1 is #42): Skip design frees every ticket left, and its card has the new state at once.
        try await store.skipIssueDesign("t1")
        XCTAssertNil(store.deliveries["t1"]?.designWait)
        XCTAssertNil(store.deliverySummaries["octo/loft#42"]?.designWait)
        XCTAssertEqual(api.designSkips, ["octo/loft#42:44", "octo/loft#42"])

        do {
            try await store.skipDesign(repo: "octo/loft", spec: 42)
            XCTFail("nothing waits any more")
        } catch {
            XCTAssertEqual(APIError.from(error).localizedDescription, "No ticket of spec #42 waits for the design.")
        }
    }
}
