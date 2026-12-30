import XCTest
@testable import LoftKit

/// #744: a Follow-up (spec #733) on the iPhone's and the Mac's Issues: its record decodes from the server's issue, its
/// card and page say what the web's do, its section or column hides and shows, and its page's actions call the web's
/// routes.
final class FollowUpTests: XCTestCase {
    private let now = JSONCoding.parseDate("2026-12-14T12:00:00Z")!

    /// An issue as `GET /api/issues` sends one (backend db.rs `Task` with its `FollowUp`).
    private func issue(_ id: String = "f1", status: String = "inbox", severity: String = "high", rewrite: String = "null") throws -> HBTask {
        try JSONCoding.decoder.decode(HBTask.self, from: Data(#"""
        {"id":"\#(id)","title":"Session token written in plain text to sync.log","description":"The sync worker logs the token.","kind":"work",
         "status":"\#(status)","priority":"normal","project":"kiln","agent_id":null,"parent_id":null,"depends_on":[],"due_at":null,
         "created_by":"sec1","note":"","summary":"","error":"","created_at":"2026-12-14T11:20:00Z","updated_at":"2026-12-14T11:50:00Z",
         "started_at":null,"completed_at":null,"labels":["follow-up"],"owner":"","github":null,
         "follow_up":{"severity":"\#(severity)","found_by":"sec1","found_by_name":"Kiln Security","role":"security","ticket":416,"ticket_id":"t416",
           "ticket_title":"Sync worker","ticket_repo":"acme/kiln","delivery_repo":"acme/kiln","delivery_spec":410,"spec_id":"s410","seen":3,
           "seen_again":[{"by":"qa1","by_name":"Kiln QA","role":"qa","ticket":417,"ticket_id":"","ticket_title":"","ticket_repo":"","delivery_repo":"","delivery_spec":0,"at":"2026-12-14T11:00:00Z"},
                         {"by":"qa1","by_name":"Kiln QA","role":"qa","ticket":419,"ticket_id":"","ticket_title":"","ticket_repo":"","delivery_repo":"","delivery_spec":0,"at":"2026-12-14T11:48:00Z"}],
           "closed":null,"rewrite":\#(rewrite)}}
        """#.utf8))
    }

    func testAFollowUpDecodesFromTheServersIssue() throws {
        let t = try issue()
        XCTAssertTrue(FollowUps.isFollowUp(t))
        let f = try XCTUnwrap(t.followUp)
        XCTAssertEqual(f.severity, "high")
        XCTAssertEqual(FollowUps.severity(t), .high)
        XCTAssertEqual(f.foundBy, "sec1")
        XCTAssertEqual(f.foundByName, "Kiln Security")
        XCTAssertEqual(f.role, "security")
        XCTAssertEqual(f.ticket, 416)
        XCTAssertEqual(f.specId, "s410")
        XCTAssertEqual(f.timesSeen, 3)
        XCTAssertEqual(f.seenAgain.map(\.ticket), [417, 419])
        XCTAssertEqual(FollowUps.lastSeen(t), JSONCoding.parseDate("2026-12-14T11:48:00Z"))
        XCTAssertNil(f.closed)
        XCTAssertNil(f.rewrite)
        XCTAssertEqual(FollowUps.otherLabels(t), [], "the mark shows as its own badge, not as a label")

        // One labelled by hand has no record yet: low, seen once. An issue that isn't one has none either.
        var plain = t
        plain.followUp = nil
        XCTAssertEqual(FollowUps.severity(plain), .low)
        XCTAssertEqual(FollowUps.severity(try issue(severity: "urgent")), .low, "an unknown severity reads as low")
        plain.labels = ["bug"]
        XCTAssertFalse(FollowUps.isFollowUp(plain))
        let bare = try JSONCoding.decoder.decode(FollowUp.self, from: Data(#"{"severity":"medium"}"#.utf8))
        XCTAssertEqual(bare.timesSeen, 1)
        XCTAssertEqual(bare.foundBy, "")
    }

    /// The card: "Follow-up · Kiln Security on #416 · seen 3× · kiln" (and its age on the Mac); "seen" only from 2.
    func testTheCardSaysWhoFoundItWhereAndHowOften() throws {
        let t = try issue()
        XCTAssertEqual(FollowUps.cardLine(t, finder: FollowUps.finder(t.followUp!, current: nil)), "Follow-up · Kiln Security on #416 · seen 3× · kiln")
        XCTAssertEqual(FollowUps.cardLine(t, finder: "Sentinel", age: "40m"), "Follow-up · Sentinel on #416 · seen 3× · kiln · 40m", "the agent's name now")
        var once = t
        once.followUp?.seen = 1
        once.followUp?.ticket = 0
        XCTAssertEqual(FollowUps.cardLine(once, finder: "Kiln Security"), "Follow-up · Kiln Security · kiln", "the final review has no ticket")
        var nobody = once
        nobody.followUp?.foundByName = ""
        XCTAssertEqual(FollowUps.finder(nobody.followUp!, current: nil), "Security", "else its role")
        XCTAssertEqual(FollowUps.age(t.createdAt, now: now), "40m")
        XCTAssertEqual(FollowUps.age(now.addingTimeInterval(-20), now: now), "now")
        XCTAssertEqual(FollowUps.severity(t).word, "High", "a severity always has its word")
        XCTAssertEqual(FollowUps.Severity.allCases.map(\.word), ["Low", "Medium", "High"])
    }

    func testThePageSaysWhoFoundItOnWhichSpecAndTheLastSighting() throws {
        let t = try issue()
        XCTAssertEqual(FollowUps.foundLine(t, finder: "Kiln Security", spec: "Offline sync", now: now),
                       "Found by Kiln Security on #416 of spec Offline sync · seen 3 times, last on #419 12m ago")
        var once = t
        once.followUp?.seen = 1
        once.followUp?.seenAgain = []
        XCTAssertEqual(FollowUps.foundLine(once, finder: "Kiln Security", spec: nil, now: now), "Found by Kiln Security on #416")
        XCTAssertEqual(FollowUps.foundLine(once, finder: nil, spec: nil, now: now), "Handed in 40m ago")
    }

    /// High, medium, low, then the most recently seen; closed ones last.
    func testFollowUpsAreOrderedBySeverityThenLastSeen() throws {
        var high = try issue("h")
        var medOld = try issue("mo", severity: "medium")
        medOld.followUp?.seenAgain = []
        medOld.createdAt = now.addingTimeInterval(-86_400)
        var medNew = try issue("mn", severity: "medium")
        medNew.followUp?.seenAgain = [.init(ticket: 420, at: now.addingTimeInterval(-60))]
        let low = try issue("l", severity: "low")
        high.status = "inbox"
        let closedHigh = try issue("c", status: "done")
        let sorted = [low, closedHigh, medOld, high, medNew].sorted(by: FollowUps.order).map(\.id)
        XCTAssertEqual(sorted, ["h", "mn", "mo", "l", "c"])
    }

    /// The iPhone's list and the Mac's board keep Follow-ups apart from the other issues, and the filter hides them.
    func testTheFilterHidesAndShowsTheFollowUps() throws {
        let fu = try issue("fu")
        let gone = try issue("gone", status: "cancelled")
        var plain = try issue("plain")
        plain.labels = []
        plain.followUp = nil

        let shown = FollowUps.split([plain, fu, gone], show: true)
        XCTAssertEqual(shown.issues.map(\.id), ["plain"])
        XCTAssertEqual(shown.followUps.map(\.id), ["fu", "gone"])
        let hidden = FollowUps.split([plain, fu, gone], show: false)
        XCTAssertEqual(hidden.issues.map(\.id), ["plain"], "hidden, they don't join the other issues")
        XCTAssertEqual(hidden.followUps, [])

        // The Mac board: the Issues column never has them; the Follow-ups column has the closed ones only when asked.
        XCTAssertEqual(SpecViews.boardIssues([plain, fu], [], showClosed: false).map(\.id), ["plain"])
        XCTAssertEqual(SpecViews.boardFollowUps([plain, fu, gone], showClosed: false).map(\.id), ["fu"])
        XCTAssertEqual(SpecViews.boardFollowUps([plain, fu, gone], showClosed: true).map(\.id), ["fu", "gone"])
    }

    /// The page's actions are the web's FollowUpPanel requests (frontend api.ts).
    func testThePagesActionsCallTheWebsRoutes() {
        func r(_ a: FollowUpRequest) -> String {
            let x = a.request("f1")
            let body = x.body.flatMap { try? String(data: JSONEncoder().encode($0), encoding: .utf8) } ?? "-"
            return "\(x.method) \(x.path) \(body)"
        }
        XCTAssertEqual(r(.severity(.medium)), #"PATCH /issues/f1 {"severity":"medium"}"#)
        XCTAssertEqual(r(.dismiss(reason: "Not worth it")), #"POST /issues/f1/dismiss {"reason":"Not worth it"}"#)
        XCTAssertEqual(r(.reopen), #"PATCH /issues/f1 {"status":"inbox"}"#)
        XCTAssertEqual(r(.start), "POST /issues/f1/start-delivery -")
        XCTAssertEqual(r(.fixChoices), "GET /issues/f1/fix-choices -")
        let fix = FollowUpRequest.fix(repo: "acme/kiln", spec: 410).request("f1")
        XCTAssertEqual("\(fix.method) \(fix.path)", "POST /issues/f1/fix-in-delivery")
        XCTAssertEqual(fix.body?["repo"]?.stringValue, "acme/kiln")
        XCTAssertEqual(fix.body?["spec"], .number(410))
    }

    func testFixInThisDeliverysChoicesDecodeAndSayWhichFoundIt() throws {
        let cs = try JSONCoding.decoder.decode([FixChoice].self, from: Data(#"""
        [{"repo":"acme/kiln","spec":410,"title":"Offline sync","pr":412,"line":"#410 · In Delivery · 3 of 5 tickets","found_it":true,"reopens":false},
         {"repo":"acme/kiln","spec":420,"title":"Export to CSV","pr":425,"line":"#420 · Done, PR #425 not merged · Loft reopens it","found_it":false,"reopens":true}]
        """#.utf8))
        XCTAssertEqual(cs.map(\.label), ["Offline sync (found it)", "Export to CSV · Loft reopens it"])
        XCTAssertEqual(cs.map(\.id), ["acme/kiln#410", "acme/kiln#420"])
    }

    /// The page section's states, worded like the web's panel.
    func testThePageSectionSaysWhereItStands() throws {
        let names = ["lead1": "Kiln Lead", "qa1": "Kiln QA"]
        func panel(_ t: HBTask) -> FollowUps.Panel { FollowUps.panel(t, name: { names[$0] }, now: now) }
        XCTAssertEqual(panel(try issue()), .open)

        let rewrite = #"{"lead":"lead1","lead_name":"Lead","at":"2026-12-14T11:58:48Z","repo":"","spec":0,"spec_title":""}"#
        var working = try issue(status: "in_progress", rewrite: rewrite)
        working.followUp?.closed = nil
        XCTAssertEqual(panel(working), .working(text: "Kiln Lead is checking it still happens and writing the ticket…", since: JSONCoding.parseDate("2026-12-14T11:58:48Z")))
        working.followUp?.rewrite?.spec = 410
        working.followUp?.rewrite?.specTitle = "Offline sync"
        XCTAssertEqual(panel(working), .working(text: "Kiln Lead is checking it still happens and adding it to Offline sync…", since: JSONCoding.parseDate("2026-12-14T11:58:48Z")))

        var asking = try issue(status: "blocked", rewrite: rewrite)
        asking.error = "redact only the token, or drop request logging?"
        XCTAssertEqual(panel(asking), .asking(text: "Needs you: Kiln Lead asks: redact only the token, or drop request logging?"))
        XCTAssertEqual(FollowUps.answerItem(asking), "task:f1:blocked")

        var dismissed = try issue(status: "cancelled")
        dismissed.followUp?.closed = .init(by: "user", reason: "Only debug builds log this.", at: now.addingTimeInterval(-2 * 86_400))
        XCTAssertEqual(panel(dismissed), .closed(text: "You dismissed it 2d ago: “Only debug builds log this.”"))
        dismissed.followUp?.closed?.reason = ""
        XCTAssertEqual(panel(dismissed), .closed(text: "You dismissed it 2d ago."))

        var gone = try issue(status: "done")
        gone.followUp?.closed = .init(by: "qa1", byName: "QA", role: "qa", commit: "a1b2c3d4e5", at: now)
        XCTAssertEqual(panel(gone), .closed(text: "Kiln QA says it no longer happens, at a1b2c3d."))
        gone.followUp?.closed = .init(by: "lead1", byName: "Lead", reason: "The retry no longer logs the request.")
        XCTAssertEqual(panel(gone), .closed(text: "Kiln Lead: The retry no longer logs the request."))
    }

    /// The store sends each action and keeps the issue the server answers with: the page shows it at once.
    @MainActor
    func testThePagesActionsReachTheServerAndTheIssueFollows() async throws {
        let api = FixtureAPI(followUps: true)
        let store = LoftStore(api: api, cache: SnapshotStore(url: FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)))
        store.activate()
        for _ in 0..<50 where !store.canWrite || !store.supportsTasks || store.task("f1") == nil { try await Task.sleep(for: .milliseconds(100)) }
        XCTAssertEqual(FollowUps.severity(try XCTUnwrap(store.task("f1"))), .high)

        try await store.followUp("f1", .severity(.low))
        XCTAssertEqual(FollowUps.severity(try XCTUnwrap(store.task("f1"))), .low)
        try await store.followUp("f1", .dismiss(reason: "Not worth it"))
        XCTAssertEqual(store.task("f1")?.state, .cancelled)
        try await store.followUp("f1", .reopen)
        XCTAssertEqual(store.task("f1")?.state, .inbox)

        let choices = try await store.fixChoices("f2")
        XCTAssertEqual(choices.first?.foundIt, true)
        try await store.startFollowUp("f2", .fix(repo: choices[0].repo, spec: choices[0].spec))
        guard case .working(let text, _) = FollowUps.panel(try XCTUnwrap(store.task("f2")), name: { store.agent($0)?.name }) else { return XCTFail("the Lead has it") }
        XCTAssertEqual(text, "Orchestrator is checking it still happens and adding it to Implement settings functionality…")
        try await store.startFollowUp("f3", .start)
        XCTAssertEqual(store.task("f3")?.state, .inProgress)
        let none = try await store.fixChoices("f3")
        XCTAssertEqual(none, [], "no Fix while the Lead has it")

        XCTAssertEqual(api.followUpActions, ["severity:f1:low", "dismiss:f1:Not worth it", "reopen:f1", "fix:f2:octo/loft#42", "start:f3"])
    }
    /// A Follow-up's Needs you item, as the server sends it (needs_you.rs): its severity leads the title, and Dismiss and
    /// Fix in this Delivery ask first (why; which spec) instead of running from the button, as on its page and the web.
    func testAFollowUpsNeedsYouItemShowsItsSeverityAndItsDismissAndFixAskFirst() throws {
        let item = try JSONCoding.decoder.decode(NeedsYouItem.self, from: Data(#"""
        {"id":"follow_up:f1","type":"follow_up","urgency":2,"task_id":"f1","title":"Session token in sync.log","reason":"Kiln Security found it on #416.",
         "text":"","severity":"high","actions":[
          {"kind":"start_follow_up","label":"Start delivery","method":"POST","path":"/api/issues/f1/start-delivery","body":{}},
          {"kind":"fix_follow_up","label":"Fix in this Delivery","method":"POST","path":"/api/issues/f1/fix-in-delivery","body":{"repo":"acme/kiln","spec":410}},
          {"kind":"dismiss_follow_up","label":"Dismiss","method":"POST","path":"/api/issues/f1/dismiss","body":{"reason":""}},
          {"kind":"open","label":"Open issue","target":{"screen":"task","task_id":"f1"}}]}
        """#.utf8))
        XCTAssertEqual(item.followUpSeverity, .high)
        XCTAssertEqual(item.actions.map(\.followUpAsk), [nil, .fix, .dismiss, nil])
        XCTAssertNil(item.doneAction, "Dismiss isn't the Done check")
        let other = try JSONCoding.decoder.decode(NeedsYouItem.self, from: Data(#"{"id":"x","type":"task_blocked","urgency":3,"title":"t","reason":"r","text":"","actions":[]}"#.utf8))
        XCTAssertNil(other.followUpSeverity)
        // What they then send is typed by its answer: an edit comes back as the issue, a start as the Lead's reply.
        XCTAssertEqual(FollowUpEdit.dismiss(reason: "Dup").request, .dismiss(reason: "Dup"))
        XCTAssertEqual(FollowUpStart.fix(repo: "acme/kiln", spec: 410).request, .fix(repo: "acme/kiln", spec: 410))
    }
}
