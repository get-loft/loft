import XCTest
@testable import LoftKit

final class IssueLinkTests: XCTestCase {
    private let host = "my-mac.ts.net"

    func testAMarkdownLinkToAnIssue() {
        XCTAssertEqual(IssueLink.ids(in: "Start [Loft issue links](/issues/abc-123) when you can.", loftHost: host), ["abc-123"])
    }

    func testAFullURLOnTheConnectedLoft() {
        XCTAssertEqual(IssueLink.ids(in: "See http://my-mac.ts.net:4000/issues/t1 and [it](https://MY-MAC.ts.net/issues/t2/)", loftHost: host), ["t1", "t2"])
    }

    func testAnotherHostIsNotALoftIssue() {
        XCTAssertEqual(IssueLink.ids(in: "[Redmine](https://redmine.example.com/issues/42) https://other.example/issues/t1", loftHost: host), [])
        XCTAssertNil(IssueLink.id(from: URL(string: "https://redmine.example.com/issues/42")!, loftHost: host))
        XCTAssertNil(IssueLink.id(from: URL(string: "https://my-mac.ts.net/issues/t1")!, loftHost: nil), "no Loft connected: only relative links")
    }

    func testEachIssueOnceInOrder() {
        XCTAssertEqual(IssueLink.ids(in: "[a](/issues/t2) [b](/issues/t1) [c](/issues/t2)", loftHost: host), ["t2", "t1"])
    }

    func testOtherLinksAreNotIssues() {
        let text = """
        [PR](https://github.com/octo/loft/pull/12) [GitHub issue](https://github.com/octo/loft/issues/42)
        [agent](/agents/dev) [comments](/issues/t1/comments) mailto:x@y.z /issues/t9 in plain text
        """
        XCTAssertEqual(IssueLink.ids(in: text, loftHost: "github.com"), [])
    }

    func testIdFromURL() {
        XCTAssertEqual(IssueLink.id(from: URL(string: "/issues/t1")!, loftHost: host), "t1")
        XCTAssertNil(IssueLink.id(from: URL(string: "loft://issues/t1")!, loftHost: host))
        XCTAssertNil(IssueLink.id(from: URL(string: "/issues/")!, loftHost: host))
    }
}
