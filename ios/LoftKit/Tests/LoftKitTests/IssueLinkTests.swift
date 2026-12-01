import XCTest
@testable import LoftKit

final class IssueLinkTests: XCTestCase {
    func testAMarkdownLinkToAnIssue() {
        XCTAssertEqual(IssueLink.ids(in: "Start [Loft issue links](/issues/abc-123) when you can."), ["abc-123"])
    }

    func testAFullLoftURL() {
        XCTAssertEqual(IssueLink.ids(in: "See http://my-mac.ts.net:4000/issues/t1 and [it](https://loft.example/issues/t2/)"), ["t1", "t2"])
    }

    func testEachIssueOnceInOrder() {
        XCTAssertEqual(IssueLink.ids(in: "[a](/issues/t2) [b](/issues/t1) [c](/issues/t2)"), ["t2", "t1"])
    }

    func testOtherLinksAreNotIssues() {
        let text = """
        [PR](https://github.com/octo/loft/pull/12) [GitHub issue](https://github.com/octo/loft/issues/42)
        [agent](/agents/dev) [comments](/issues/t1/comments) mailto:x@y.z /issues/t9 in plain text
        """
        XCTAssertEqual(IssueLink.ids(in: text), [])
    }

    func testIdFromURL() {
        XCTAssertEqual(IssueLink.id(from: URL(string: "/issues/t1")!), "t1")
        XCTAssertNil(IssueLink.id(from: URL(string: "loft://issues/t1")!))
        XCTAssertNil(IssueLink.id(from: URL(string: "/issues/")!))
    }
}
