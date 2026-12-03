import XCTest
@testable import LoftKit

/// The Clean screen's state, shared by the iPhone and the Mac (#860), against the fixture's workspaces.
@MainActor
final class CleanModelTests: XCTestCase {
    private func model(_ api: FixtureAPI = FixtureAPI()) async throws -> CleanModel {
        let store = LoftStore(api: api, cache: SnapshotStore(url: FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)))
        store.activate()
        for _ in 0..<50 where !(store.canWrite && store.info != nil) { try await Task.sleep(for: .milliseconds(100)) }
        XCTAssertTrue(store.canWrite)
        let m = CleanModel(store: store, names: ["a2": "Loft Reviewer"])
        await m.load()
        return m
    }
    private func item(_ m: CleanModel, _ agent: String, _ rel: String) throws -> CleanItem {
        try XCTUnwrap(m.items?.first { $0.agent == agent && $0.rel == rel })
    }

    func testLoadListsEverythingUntickedWithWhatIdleAgentsLeftRunning() async throws {
        let m = try await model()
        XCTAssertEqual(m.items?.count, 9)
        XCTAssertTrue(m.ticked.isEmpty)
        XCTAssertEqual(m.left["a2"]?.count, 2)
        XCTAssertEqual(m.name("a2"), "Loft Reviewer")
        XCTAssertEqual(m.name("0123456789"), "Deleted agent 01234567")
        XCTAssertNil(m.error)
    }

    /// A sweep going on when the user's clean ends: the sheet keeps the clean's own log, finished, so Done works (#922).
    func testTheSheetKeepsItsOwnCleansLogNotASweepGoingOnBesideIt() async throws {
        let api = FixtureAPI()
        api.sweeping = CleanLog(at: Date(), what: "Daily sweep", title: "Daily sweep…", running: true, lines: [], skipped: [], freedBytes: 0, removed: 0, failed: 0)
        let m = try await model(api)
        let path = try item(m, "a2", "test-run.log").path
        let reloaded = expectation(description: "reloaded")
        // The reload after a clean takes a moment: the poll goes on meanwhile.
        m.clean([path]) { try? await Task.sleep(for: .seconds(2)); reloaded.fulfill() }
        await fulfillment(of: [reloaded], timeout: 10)
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(m.log?.what, "Clean all")
        XCTAssertEqual(m.log?.running, false)
    }

    func testTickingAndUnticking() async throws {
        let m = try await model()
        let log = try item(m, "a2", "test-run.log")
        m.tick(log.path, true)
        XCTAssertEqual(m.ticked, [log.path])
        XCTAssertEqual(CleanItem.chosen(shown: m.items ?? [], inside: m.inside, ticked: m.ticked).map(\.rel), ["test-run.log"])
        m.tick(log.path, false)
        XCTAssertTrue(m.ticked.isEmpty)
    }

    func testChecksFillInAndUntickWhatIsNotSafe() async throws {
        let m = try await model()
        let clone = try item(m, "a2", "loft-review")
        m.tick(clone.path, true)
        let checking = Task { await m.runCheck(clone) }
        await Task.yield()
        XCTAssertTrue(m.isChecking(clone.path))
        XCTAssertFalse(m.ticked.contains(clone.path), "not deletable while it is checked")
        await checking.value
        XCTAssertEqual(m.check(of: clone.path)?.state, "unsafe")
        XCTAssertFalse(m.isChecking(clone.path))
        XCTAssertFalse(clone.tickable(after: m.check(of: clone.path)))
    }

    func testACheckFoundSafeLeavesTheTickToTheUser() async throws {
        let m = try await model()
        let worktree = try item(m, "a2", "wt-253")
        await m.runCheck(worktree)
        XCTAssertEqual(m.check(of: worktree.path)?.state, "safe")
        XCTAssertTrue(worktree.tickable(after: m.check(of: worktree.path)))
        XCTAssertFalse(m.ticked.contains(worktree.path))
    }

    func testACheckFromBeforeAReloadChangesNothing() async throws {
        let m = try await model()
        let clone = try item(m, "a2", "loft-review")
        let stale = Task { await m.runCheck(clone) }
        await Task.yield()
        await m.load()
        XCTAssertNil(m.checks[clone.path] as GitCheck??, "the reload drops every result")
        await stale.value
        XCTAssertNil(m.checks[clone.path] as GitCheck??, "the old result never lands on the new list")
    }

    func testAFailedCheckSaysWhy() async throws {
        let store = LoftStore(api: FixtureAPI(mode: .offline), cache: SnapshotStore(url: FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)))
        let m = CleanModel(store: store, names: [:])
        await m.load()
        XCTAssertNotNil(m.error, "the list couldn't load")
        let clone = CleanItem(agent: "a", path: "/w/a/x", rel: "x", name: "x", kind: "clone", bytes: 1, changed: Date(), command: "",
                              label: "", note: "", warning: "", ticked: false, blocked: "", opens: false, toCheck: true)
        await m.runCheck(clone)
        XCTAssertEqual(m.check(of: clone.path)?.state, "unknown")
        XCTAssertEqual(m.check(of: clone.path)?.lines.first?.hasPrefix("Can't check: "), true)
    }
}
