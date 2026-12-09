import XCTest
@testable import LoftKit

/// #1126: a Delivery whose UI tickets wait for the design (`design_wait`, #1124) says so on the iPhone and Mac cards,
/// worded like the web's DesignWait.tsx, instead of a bare "Running.".
final class DesignWaitTests: XCTestCase {
    private func delivery(_ json: String) throws -> IssueDelivery {
        try JSONCoding.decoder.decode(IssueDelivery.self, from: Data(json.utf8))
    }

    func testARunningDeliveryNamesTheTicketsWaitingForTheDesign() throws {
        let d = try delivery(#"""
        {"state":"running","started":true,"agent_id":null,"agent_name":null,"pr":null,"state_line":{"tone":"running","text":"Running."},
         "design_wait":{"tickets":["#41"],"designer":{"agent_id":"d1","agent_name":"Iris"}}}
        """#)
        XCTAssertEqual(d.designWait?.designer?.agentName, "Iris")
        XCTAssertEqual(d.designWaitLine, "#41 waits for your design approval. It starts once you approve the mockup in the UI grill.")
        XCTAssertEqual(d.progressLine(issue: 41), "Started. #41 closes when the PR merges.", "no agent is on it yet, but none is gone")
    }

    func testBeforeStartItCountsThemAndAfterItNamesThem() {
        let two = IssueDelivery.DesignWait(tickets: ["#41", "#42"])
        XCTAssertEqual(two.text(started: false), "2 UI tickets wait for your design approval. They start once you approve the mockups in the UI grill.")
        XCTAssertEqual(IssueDelivery.DesignWait(tickets: ["#41", "#42", "#43"]).text(started: true),
                       "#41, #42 and #43 wait for your design approval. They start once you approve the mockups in the UI grill.")
        XCTAssertEqual(IssueDelivery.DesignWait(tickets: ["“Fix. Then ship”"]).text(started: true),
                       "“Fix. Then ship” waits for your design approval. It starts once you approve the mockup in the UI grill.")
    }

    func testNothingWaitsWithoutIt() throws {
        let d = try delivery(#"{"state":"running","started":true,"agent_id":null,"agent_name":null,"pr":7}"#)
        XCTAssertNil(d.designWaitLine, "no design_wait, or an older backend")
        XCTAssertEqual(d.progressLine(issue: 41), "Started on PR #7; the agent building it is gone. #41 closes when the PR merges.")
    }
}
