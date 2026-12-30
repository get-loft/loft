import XCTest
@testable import Loft
@testable import LoftKit

/// The chat's issue card: VoiceOver reads the same `#number title` the card shows (#1159).
final class IssueCardTests: XCTestCase {
    private func task(_ title: String, github: HBTask.GitHubLink? = nil) -> HBTask {
        var t = HBTask(id: "t", title: title, description: "", kind: "work", status: "inbox", priority: "normal", project: "shop", agentId: nil,
                       parentId: nil, dependsOn: [], dueAt: nil, createdBy: "user", note: "", summary: "", error: "",
                       createdAt: .now, updatedAt: .now, startedAt: nil, completedAt: nil)
        t.github = github
        return t
    }

    func testTheSpokenNameCarriesTheVisibleNumberAndTitle() {
        let mirrored = task("Offline mode for the shop", github: .init(repo: "kiln/shop", number: 812, url: "", state: "open"))
        XCTAssertEqual(IssueCard.heading(mirrored), "#812 Offline mode for the shop")
        let spoken = IssueCard.spokenName(mirrored, isSpec: true, relation: "0 of 1 ticket done")
        XCTAssertTrue(spoken.hasPrefix("Spec #812: Offline mode for the shop, "), spoken)
        XCTAssertTrue(spoken.hasSuffix(", 0 of 1 ticket done"), spoken)
    }

    func testALoftOnlyIssueHasNoNumber() {
        let local = task("Renew the domain")
        XCTAssertEqual(IssueCard.heading(local), "Renew the domain")
        XCTAssertTrue(IssueCard.spokenName(local, isSpec: false, relation: nil).hasPrefix("Ticket: Renew the domain, "))
    }
}
