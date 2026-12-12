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
}
