import XCTest
@testable import LoftKit

/// Merge in Needs you asks first on the iPhone and the Mac (#901): it names the method and the branch it goes into, and
/// Confirm merges only what was on screen.
@MainActor
final class NeedsYouMergeTests: XCTestCase {
    private func pr(sha: String = "abc", base: String = "main", method: String = "squash", from: String = "fix/login") throws -> NeedsYouItem {
        try JSONCoding.decoder.decode(NeedsYouItem.self, from: Data("""
            {"id": "pr:pr1:\(sha)", "type": "pr_ready", "urgency": 1, "title": "acme/kiln#7: Fix login", "reason": "Ready to merge.",
             "text": "\(from) → \(base) · +4 −1 in 2 files", "branches": {"from": "\(from)", "into": "\(base)"},
             "actions": [
               {"kind": "merge", "label": "Merge", "method": "POST", "path": "/api/pull-requests/pr1/merge", "body": {"method": "\(method)", "sha": "\(sha)", "base": "\(base)", "ready": true}},
               {"kind": "open", "label": "Open pull request", "target": {"url": "https://github.com/acme/kiln/pull/7"}}]}
            """.utf8))
    }

    private func plan() throws -> NeedsYouItem {
        try JSONCoding.decoder.decode(NeedsYouItem.self, from: Data("""
            {"id": "merge:loft:shop:1", "type": "delivery_merge", "urgency": 1, "title": "Merge \\"Menu sync\\"", "reason": "Its reviews passed.", "text": "",
             "branches": {"from": "spec/1-menu-sync", "into": "main in api and master in web"},
             "actions": [{"kind": "merge", "label": "Merge", "method": "POST", "path": "/api/deliveries/merge", "body": {"repo": "loft:shop", "spec": 1, "into": "main in api and master in web"}}]}
            """.utf8))
    }

    /// What's read of a drawn text, without the marks that only place its breaks and its direction.
    private func read(_ drawn: String) -> String { String(String.UnicodeScalarView(drawn.unicodeScalars.filter { !"\u{200B}\u{200E}\u{2066}\u{2069}".unicodeScalars.contains($0) })) }

    func testItNamesTheMethodAndTheBranchItGoesInto() throws {
        let ask = try XCTUnwrap(MergeAsk(try pr()))
        XCTAssertEqual([ask.title, ask.message, ask.confirm].map(read), ["Merge into main?", "fix/login → main\nSquash and merge, on GitHub.", "Confirm squash"])
        let rebase = try XCTUnwrap(MergeAsk(try pr(base: "develop", method: "rebase")))
        XCTAssertEqual([rebase.title, rebase.confirm].map(read), ["Merge into develop?", "Confirm rebase"])
    }

    func testAPlanKeptInLoftAsksToo() throws {
        let ask = try XCTUnwrap(MergeAsk(try plan()))
        XCTAssertEqual(read(ask.title), "Merge into main in api and master in web?")
        XCTAssertEqual(ask.confirm, "Confirm merge")
        XCTAssertEqual(read(ask.message), "spec/1-menu-sync → main in api and master in web\nCreate merge commit, in the Dev's clone. Your copy of the project isn't touched.")
    }

    func testAnOlderServersMergeStillAsks() throws {
        var i = try pr()
        i.branches = nil
        let ask = try XCTUnwrap(MergeAsk(i))
        XCTAssertEqual([ask.title, ask.message, ask.confirm], ["Merge?", "Squash and merge, on GitHub.", "Confirm squash"])
        i.actions.removeFirst()
        XCTAssertNil(MergeAsk(i), "no Merge, nothing to ask")
    }

    func testConfirmTakesOnlyWhatWasOnScreen() throws {
        let ask = try XCTUnwrap(MergeAsk(try pr()))
        XCTAssertTrue(ask.stillOffered(in: [try plan(), try pr()]))
        XCTAssertFalse(ask.stillOffered(in: [try pr(sha: "def")]), "a new commit")
        XCTAssertFalse(ask.stillOffered(in: [try pr(base: "develop")]), "another branch, with the same id")
        XCTAssertFalse(ask.stillOffered(in: [try pr(method: "merge")]), "another method")
        XCTAssertFalse(ask.stillOffered(in: [try plan()]), "not ready any more: it left the list")
        XCTAssertEqual(ask.action.body(text: nil, clientId: "c"), ["method": "squash", "sha": "abc", "base": "main", "ready": true], "what the server checks")
    }

    func testTheSecondClickOfADoubleClickDoesntConfirm() throws {
        let ask = try XCTUnwrap(MergeAsk(try pr(), at: Date(timeIntervalSince1970: 100)))
        XCTAssertFalse(ask.takesPress(at: Date(timeIntervalSince1970: 100.3)))
        XCTAssertTrue(ask.takesPress(at: Date(timeIntervalSince1970: 100.6)))
    }

    func testTheBranchesShowOnceAndWhole() throws {
        XCTAssertEqual(try pr().textBesideBranches, "+4 −1 in 2 files")
        XCTAssertEqual(try plan().textBesideBranches, "")
        let long = "release_candidate_2027_first_quarter_storefront_and_kitchen"
        XCTAssertEqual(long.breakable.unicodeScalars.filter { $0 != "\u{200B}" }.map(String.init).joined(), long, "only places to break are added")
        // The confirm too: without them an alert breaks the name with a hyphen that isn't in it.
        let ask = try XCTUnwrap(MergeAsk(try pr(base: long, from: long)))
        XCTAssertTrue(ask.title.contains(long.breakable))
        XCTAssertEqual(ask.message.components(separatedBy: long.breakable).count, 3)
        XCTAssertEqual("main in api and master in web".drawnBranch, "\u{2066}main in api and master in web\u{2069}", "short words break only at the spaces")
    }

    func testARightToLeftNameDoesntSwapTheBranches() throws {
        let ask = try XCTUnwrap(MergeAsk(try pr(from: "אבג/fix")))
        XCTAssertTrue(ask.message.hasPrefix("\u{200E}\u{2066}אבג/fix\u{2069} → \u{2066}main\u{2069}\n"), ask.message)
    }
}
