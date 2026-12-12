import XCTest
@testable import LoftKit

/// #702: the iPhone's Delivery card shows the web's measures line (#701), its time, Change rounds and Actions minutes,
/// in the same words and order, live while it runs and final once it ended.
final class DeliveryMeasuresTests: XCTestCase {
    private func delivery(_ json: String) throws -> IssueDelivery {
        try JSONCoding.decoder.decode(IssueDelivery.self, from: Data(json.utf8))
    }

    private let t0 = JSONCoding.parseDate("2026-12-11T10:00:00Z")!

    func testASpanReadsInItsTwoLargestUnitsLikeTheWeb() {
        XCTAssertEqual(IssueDelivery.span(45), "45s")
        XCTAssertEqual(IssueDelivery.span(12 * 60 + 30), "12m")
        XCTAssertEqual(IssueDelivery.span(3 * 3600 + 5 * 60 + 59), "3h 5m")
        XCTAssertEqual(IssueDelivery.span(3 * 3600), "3h")
        XCTAssertEqual(IssueDelivery.span(2 * 86400 + 4 * 3600 + 120), "2d 4h")
        XCTAssertEqual(IssueDelivery.span(2 * 86400), "2d")
        XCTAssertEqual(IssueDelivery.span(-5), "0s")
    }

    func testWhileItRunsTheLineSaysHowLongSoFarAndMovesWithTheClock() throws {
        let d = try delivery(#"""
        {"state":"running","started":true,"agent_id":null,"agent_name":null,"pr":57,"actions_minutes":18,"actions_weighted":18,
         "measures":{"started_at":"2026-12-11T10:00:00Z","ended_at":null,"elapsed_secs":4320,"live":true,"change_rounds":1,"by":{"code_reviewer":1},"final":[],"flaky":[]}}
        """#)
        XCTAssertEqual(d.measuresLine(now: t0.addingTimeInterval(72 * 60)), "1h 12m so far · 1 Change round · 18 min of Actions")
        XCTAssertEqual(d.measuresLine(now: t0.addingTimeInterval(80 * 60)), "1h 20m so far · 1 Change round · 18 min of Actions")
        XCTAssertEqual(d.measuresLine(now: t0), "1h 12m so far · 1 Change round · 18 min of Actions", "a clock behind the server's never takes the time back")
    }

    func testOnceItEndedTheLineHasTheFinalValuesWhateverTheClock() throws {
        let d = try delivery(#"""
        {"state":"ready","started":true,"agent_id":null,"agent_name":null,"pr":57,"actions_minutes":41,
         "measures":{"started_at":"2026-12-11T10:00:00Z","ended_at":"2026-12-11T13:05:00Z","elapsed_secs":11100,"live":false,"change_rounds":2,"by":{"qa":1,"ci":1}}}
        """#)
        XCTAssertEqual(d.measuresLine(now: t0.addingTimeInterval(10 * 86400)), "Took 3h 5m · 2 Change rounds · 41 min of Actions")
    }

    func testNoRoundReadsZeroChangeRoundsAndAPlanKeptInLoftHasNoActions() throws {
        let d = try delivery(#"""
        {"state":"ready","started":true,"agent_id":null,"agent_name":null,"pr":null,"actions_minutes":null,
         "measures":{"started_at":"2026-12-11T10:00:00Z","ended_at":"2026-12-11T10:48:00Z","elapsed_secs":2880,"live":false,"change_rounds":0,"by":{}}}
        """#)
        XCTAssertEqual(d.measuresLine(), "Took 48m · 0 Change rounds")
    }

    func testNoLineWithoutMeasuresOrTheirStart() throws {
        let older = try delivery(#"{"state":"running","started":true,"agent_id":null,"agent_name":null,"pr":null}"#)
        XCTAssertNil(older.measuresLine(), "an older server sends no measures")
        let unmeasured = try delivery(#"""
        {"state":"running","started":true,"agent_id":null,"agent_name":null,"pr":null,"actions_minutes":3,
         "measures":{"started_at":null,"ended_at":null,"elapsed_secs":null,"live":false,"change_rounds":1,"by":{"qa":1}}}
        """#)
        XCTAssertNil(unmeasured.measuresLine(), "started before Loft measured it")
        let planned = try delivery(#"{"state":"planned","started":false,"agent_id":null,"agent_name":null,"pr":null,"measures":null}"#)
        XCTAssertNil(planned.measuresLine())
    }
}
