import XCTest
@testable import LoftKit

/// One wording for opening a pull request, issue or repository (#1159), as the server's Needs you items and the web say it.
final class OpenLabelTests: XCTestCase {
    func testTheLabelsNameTheThingNotTheHost() {
        XCTAssertEqual([OpenLabel.pullRequest, OpenLabel.issue, OpenLabel.repository], ["Open pull request", "Open issue", "Open repository"])
    }

    func testNeedsYouOpensPullRequestsAndIssuesWithTheseWords() throws {
        let list = try JSONCoding.decoder.decode(NeedsYouList.self, from: Data(FixtureNeedsYou.json.utf8))
        let opens = list.items.flatMap(\.actions).filter { $0.kind == "open" }
        XCTAssertTrue(opens.contains { $0.label == OpenLabel.pullRequest })
        XCTAssertTrue(opens.contains { $0.label == OpenLabel.issue })
        XCTAssertFalse(opens.contains { $0.label == "Open PR" || $0.label.contains("GitHub") })
    }
}
