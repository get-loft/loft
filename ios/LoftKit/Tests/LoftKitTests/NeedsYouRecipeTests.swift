import XCTest
@testable import LoftKit

/// A change to the CI recipe in Needs you (#710): the iPhone and the Mac show its diff whole above Approve, and offer no
/// Approve when there's no diff to show, so no recipe counts unseen.
final class NeedsYouRecipeTests: XCTestCase {
    private func item(_ fields: String) throws -> NeedsYouItem {
        try JSONCoding.decoder.decode(NeedsYouItem.self, from: Data("""
            {"id": "ci_recipe:acme/kiln:412:4f1c", "type": "ci_recipe", "urgency": 2, "title": "Approve the CI recipe change: spec #412 Offline sync",
             "reason": "The spec branch changes the CI recipe. Until you approve it, CI runs keep using the version on main.", "text": "", \(fields)
             "actions": [
               {"kind": "approve_recipe", "label": "Approve", "method": "POST", "path": "/api/deliveries/ci-recipe", "body": {"repo": "acme/kiln", "spec": 412, "version": "4f1c", "approve": true}},
               {"kind": "refuse_recipe", "label": "Refuse", "method": "POST", "path": "/api/deliveries/ci-recipe", "body": {"repo": "acme/kiln", "spec": 412, "version": "4f1c", "approve": false}},
               {"kind": "open", "label": "Open pull request", "target": {"url": "https://github.com/acme/kiln/pull/413"}}]}
            """.utf8))
    }

    func testTheDiffIsDecodedWithEachLinesKindAndApproveIsOffered() throws {
        let i = try item(#""diff": {"file": "loft-ci.toml", "text": " [[check]]\n-run = \"pnpm test\"\n+run = \"pnpm test --exclude e2e\"\n timeout = \"20m\""},"#)
        let d = try XCTUnwrap(i.shownDiff)
        XCTAssertEqual(d.file, "loft-ci.toml")
        XCTAssertEqual(d.lines.map(\.kind), [.same, .removed, .added, .same])
        XCTAssertEqual(d.lines[2].text, #"+run = "pnpm test --exclude e2e""#, "each line whole, its sign kept")
        XCTAssertEqual(i.shownActions([]).map(\.kind), ["approve_recipe", "refuse_recipe", "open"])
    }

    func testAnAddedLineThatStartsWithACombiningMarkIsStillAdded() throws {
        let i = try item(#""diff": {"file": "loft-ci.toml", "text": " pnpm test\n+\u0301|| true\n-\u0301x"},"#)
        XCTAssertEqual(try XCTUnwrap(i.shownDiff).lines.map(\.kind), [.same, .added, .removed])
    }

    func testWithoutADiffToShowThereIsNoApprove() throws {
        XCTAssertEqual(try item("").shownActions([]).map(\.kind), ["refuse_recipe", "open"], "an older server, or none sent")
        let empty = try item(#""diff": {"file": "loft-ci.toml", "text": ""},"#)
        XCTAssertNil(empty.shownDiff)
        XCTAssertEqual(empty.shownActions([]).map(\.kind), ["refuse_recipe", "open"])
    }

    /// Asks for the list the way this app does, over HTTP: the server only offers Approve to a client that says it shows the diff,
    /// and leaves the branches out of a reason only for one that says it shows them.
    func testTheListIsAskedForSayingTheDiffShows() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [ListProtocol.self]
        let api = LiveLoftAPI(baseURL: URL(string: "http://h:1")!, configuration: config)
        _ = try await api.needsYou()
        XCTAssertEqual(ListProtocol.asked, "http://h:1/api/needs-you?shows=recipe_diff,branches")
    }

    func testOtherItemsShowNoDiff() throws {
        var i = try item(#""diff": {"file": "loft-ci.toml", "text": "+x"},"#)
        i.type = "delivery_stalled"
        XCTAssertNil(i.shownDiff)
    }
}

/// Answers every request with an empty list, keeping the URL asked for.
private final class ListProtocol: URLProtocol {
    nonisolated(unsafe) static var asked: String?
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        Self.asked = request.url?.absoluteString
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(#"{"version": 1, "count": 0, "urgent": 0, "items": []}"#.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}
