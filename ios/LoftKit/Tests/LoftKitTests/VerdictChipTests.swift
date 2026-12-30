import XCTest
@testable import LoftKit

final class VerdictChipTests: XCTestCase {
    func testAReviewerWhoAskedForChangesShowsAsChangesNotAsStillReviewing() {
        XCTAssertEqual(SpecViews.VerdictChip("pass"), .passed)
        XCTAssertEqual(SpecViews.VerdictChip("changes"), .changes)
        XCTAssertEqual(SpecViews.VerdictChip("pending"), .waiting)
        XCTAssertEqual(["pass", "changes", "pending"].map { SpecViews.VerdictChip($0).word }, ["passed", "changes", "waiting"])
        XCTAssertEqual(SpecViews.VerdictChip("changes").symbol, "xmark.circle.fill")
    }

    /// #779: Loft CI's verdict reads "Loft CI", never its key `loft_ci`; GitHub's CI reads "CI"; both after the roles.
    func testLoftCiReadsByItsNameAndGoesWithTheCiAfterTheRoles() {
        XCTAssertEqual(SpecViews.verdictName("loft_ci"), "Loft CI")
        XCTAssertEqual(SpecViews.verdictName("ci"), "CI")
        XCTAssertEqual(SpecViews.verdictName("qa"), "qa")
        let t = SpecViews.TicketLine(id: "1", number: 1, title: "T", state: "review", taskId: nil,
                                     verdicts: ["loft_ci": "changes", "qa": "pass", "ci": "pass", "code_reviewer": "pass"], current: false)
        XCTAssertEqual(t.orderedVerdicts.map { SpecViews.verdictName($0.role) }, ["code_reviewer", "qa", "CI", "Loft CI"], "the Mac's chips")
        XCTAssertEqual(t.shownVerdicts.map { SpecViews.verdictName($0.role) }, ["code_reviewer", "qa", "CI", "Loft CI"], "the iPhone's chips")
        var waiting = t
        waiting.waitingForCi = true
        XCTAssertEqual(waiting.shownVerdicts.map(\.role), ["code_reviewer", "qa"], "its label says it waits for CI")
    }
}
