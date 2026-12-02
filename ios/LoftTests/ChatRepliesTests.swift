import XCTest
@testable import Loft
@testable import LoftKit

final class ChatRepliesTests: XCTestCase {
    func testOnlyAMessageThatEndsOnAQuestionGetsReplies() {
        XCTAssertTrue(ChatReplies.asksSomething("Tests are green. Should I merge it now or wait for QA?"))
        XCTAssertTrue(ChatReplies.asksSomething("Here's what I found.\n\nWant me to open a PR?"))
        XCTAssertTrue(ChatReplies.asksSomething("Faço o merge agora?"))
        XCTAssertFalse(ChatReplies.asksSomething("Why did it fail? A missing key. I added it and the build is green."), "it answered itself")
        XCTAssertFalse(ChatReplies.asksSomething("Should I merge?\n\nNever mind, I merged it."))
        XCTAssertFalse(ChatReplies.asksSomething("```swift\nlet x = y ?? z\n```"), "a ? in code isn't a question")
        XCTAssertFalse(ChatReplies.asksSomething(""))
    }

    func testAnAskUserQuestionGetsNoSuggestions() {
        func m(_ meta: JSONValue? = nil, role: String = "assistant", kind: String = "text") -> ChatMessage {
            ChatMessage(id: 1, agentId: "a", runId: nil, role: role, kind: kind, content: "Ship it behind a flag?", meta: meta, createdAt: .now)
        }
        XCTAssertTrue(ChatReplies.wanted(for: m()))
        let question: JSONValue = ["question": ["options": .array([["label": "Behind a flag"], ["label": "Ship to everyone"]]), "answered": false]]
        XCTAssertFalse(ChatReplies.wanted(for: m(question)), "its answers are the buttons")
        XCTAssertFalse(ChatReplies.wanted(for: m(role: "user")))
        XCTAssertFalse(ChatReplies.wanted(for: m(kind: "thinking")))
    }

    func testABareYesOrNoIsDroppedForAnEitherOrQuestion() {
        let q = "Should I merge it now or wait for QA?"
        XCTAssertEqual(ChatReplies.shown(["Yes", "No", "Later"], for: q), [], "only Later is left: one isn't a choice")
        XCTAssertEqual(ChatReplies.shown(["Merge now", "Wait for QA"], for: q), ["Merge now", "Wait for QA"])
        XCTAssertEqual(ChatReplies.shown(["Yes", "No"], for: "Should I retry the failed run?"), ["Yes", "No"])
        XCTAssertEqual(ChatReplies.shown(["Sim", "Não", "Depois"], for: "Faço o merge agora ou espero?"), [])
    }
}
