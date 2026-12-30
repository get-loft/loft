// A sent grill round in the web chat (#1190): each answer under its question with the open round's marks, the
// recommendation only where it became the decision, questions cut to two lines, the Round note last, and the answers
// message as one line. Rounds sent before Loft recorded answers, and ones never sent, look as they did.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "KeyboardEvent", "localStorage", "matchMedia", "getComputedStyle"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
/** Observers still connected, so a test can say an element changed size. */
const observers = new Set<{ cb: () => void; els: Element[] }>();
class FakeResizeObserver {
  els: Element[] = [];
  cb: () => void;
  constructor(cb: () => void) {
    this.cb = cb;
  }
  observe(el: Element) {
    this.els.push(el);
    observers.add(this);
  }
  disconnect() {
    observers.delete(this);
  }
}
const resized = (el: Element) => [...observers].filter((o) => o.els.includes(el)).forEach((o) => o.cb());
Object.assign(globalThis, { ResizeObserver: FakeResizeObserver, EventSource: class { addEventListener() {} removeEventListener() {} close() {} } });

/** jsdom lays nothing out: a question's text is "long" when it says so, or once a narrower window wraps it. */
const wraps = new Set<string>();
Object.defineProperty(dom.window.HTMLElement.prototype, "scrollHeight", { configurable: true, get() { const t = this.textContent ?? ""; return t.includes("LONG") || [...wraps].some((w) => t.includes(w)) ? 80 : 40; } });
Object.defineProperty(dom.window.HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 40 });

let vite: ViteDevServer;
let GrillRound: (p: object) => ReactNode;
let MessageRow: (p: object) => ReactNode;
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ GrillRound } = await vite.ssrLoadModule("/src/pages/agents/GrillRound.tsx"));
  ({ MessageRow } = await vite.ssrLoadModule("/src/pages/agents/Chat.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const q = (id: string, text: string, sent?: object) => ({ id, text, recommendation: `rec ${id}`, options: [], ...(sent && { sent }) });
const QUESTIONS = [
  q("q1", "Charge monthly?", { state: "answered", text: "Yes", accepted: true, images: [] }),
  q("q2", "Offer a trial? LONG", { state: "answered", text: "Only 14 days", accepted: false, images: ["shot.png"] }),
  q("q3", "Teams?", { state: "discuss", text: "What about seats?", accepted: false, images: [] }),
  q("q4", "Euros?", { state: "decided", text: "rec q4", accepted: false, images: [] }),
  q("q5", "Refunds?", { state: "carried", text: null, accepted: false, images: [] }),
];
const roundMsg = (grill: object) => ({ id: 1, agent_id: "a", role: "assistant", kind: "text", content: "**Round 1**", created_at: "2026-12-10T10:00:00Z", meta: { grill: { session_id: "s1", role: "round", round: 1, topic: "Pricing", ...grill } } });
/** The session has moved on: the round is sent and the agent is working on the next. */
const waiting = { session_id: "s1", round: 1, state: "active", waiting: true, topic: "Pricing", questions: [] };

async function draw(node: ReactNode) {
  const div = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(div).render(node));
  return div;
}
const answers = (div: Element) => [...div.querySelectorAll("[data-answer]")].map((a) => `${a.getAttribute("data-answer")}: ${a.textContent!.trim()}`);

test("a sent round shows each answer under its question, the recommendation only where it is the decision", async () => {
  const div = await draw(h(GrillRound, { m: roundMsg({ sent: true, questions: QUESTIONS }), agentId: "a", session: waiting }));
  assert.match(div.textContent!, /Round 1· Pricing4 of 5 answered/);
  assert.deepEqual(answers(div), [
    "answered: Acceptedrec q1",
    "answered: Your answer: Only 14 days",
    "discuss: To discussWhat about seats?",
    "decided: Left to the agentrec q4",
    "carried: No answer · asked again next round",
  ]);
  assert.ok(!div.textContent!.includes("Recommended:"));
  assert.equal(div.querySelectorAll("[data-answer] svg:not([aria-hidden])").length, 0, "icons are hidden from screen readers");
  // The typed answer's image is a thumbnail that opens the viewer.
  const thumb = div.querySelector('[data-answer] button[aria-label="Open image 1 of your answer to question 2 full screen"]') as HTMLButtonElement;
  assert.match(thumb.querySelector("img")!.getAttribute("src")!, /shot\.png$/);
  await act(async () => thumb.click());
  assert.ok(document.querySelector('[role="dialog"]'), "the viewer opens");
  await act(async () => document.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
});

test("a long question is cut to two lines and a click or Enter shows it whole, then cuts it again", async () => {
  const div = await draw(h(GrillRound, { m: roundMsg({ sent: true, questions: QUESTIONS }), agentId: "a", session: waiting }));
  const texts = [...div.querySelectorAll("[data-question-text]")] as HTMLElement[];
  assert.deepEqual(texts.map((t) => t.getAttribute("role")), [null, "button", null, null, null], "only the long one is a button");
  const long = texts[1];
  assert.equal(long.getAttribute("aria-expanded"), "false");
  assert.ok(long.classList.contains("line-clamp-2"));
  await act(async () => long.click());
  assert.equal(long.getAttribute("aria-expanded"), "true");
  assert.ok(!long.classList.contains("line-clamp-2"));
  await act(async () => long.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Enter", bubbles: true })));
  assert.equal(long.getAttribute("aria-expanded"), "false");
  assert.ok(texts[0].classList.contains("line-clamp-2"), "a short one is cut too, and nothing shows");
});

test("a question that wraps to a third line when the window narrows becomes a button", async () => {
  const div = await draw(h(GrillRound, { m: roundMsg({ sent: true, questions: QUESTIONS }), agentId: "a", session: waiting }));
  const first = div.querySelector("[data-question-text]") as HTMLElement;
  assert.equal(first.getAttribute("role"), null);
  wraps.add("Charge monthly?");
  try {
    await act(async () => resized(first));
  } finally {
    wraps.clear();
  }
  assert.equal(first.getAttribute("role"), "button");
  assert.equal(first.getAttribute("aria-expanded"), "false");
});

test("the Round note is the card's last row, with its images", async () => {
  const div = await draw(h(GrillRound, { m: roundMsg({ sent: true, questions: QUESTIONS.slice(4), note: { text: "And VAT?", images: ["vat.png"] } }), agentId: "a", session: waiting }));
  const note = div.querySelector("[data-round-note]")!;
  assert.equal(note.parentElement!.lastElementChild, note);
  assert.match(note.textContent!, /^Anything else\?And VAT\?/);
  assert.ok(note.querySelector('button[aria-label="Open image 1 of the Round note full screen"]'));
  const none = await draw(h(GrillRound, { m: roundMsg({ sent: true, questions: QUESTIONS.slice(4) }), agentId: "a", session: waiting }));
  assert.equal(none.querySelector("[data-round-note]"), null);
});

test("a round sent before answers were recorded, or never sent, shows its questions as before", async () => {
  const old = QUESTIONS.map(({ sent: _, ...rest }) => rest);
  for (const m of [roundMsg({ questions: old }), roundMsg({ questions: old, note: { text: "ignored", images: [] } })]) {
    const div = await draw(h(GrillRound, { m, agentId: "a", session: null }));
    assert.equal(div.querySelectorAll("[data-answer]").length, 0);
    assert.equal(div.querySelectorAll('[data-question-text], [data-round-note]').length, 0);
    assert.ok(!div.textContent!.includes("answered"));
    assert.match(div.textContent!, /Recommended: rec q1/);
  }
});

const dev = { id: "a", name: "Loft Dev", avatar: { svg: "" }, role: "dev", project: "loft" };
const answersMsg = (grill: object) => ({ id: 2, agent_id: "a", role: "user", kind: "text", content: "Answers to round 1:\n\n1. Yes (rec q1)", created_at: "2026-12-10T10:05:00Z", meta: { grill: { session_id: "s1", role: "answers", round: 1, ...grill } } });
function row(m: object) {
  return draw(h(MemoryRouter, null, h(MessageRow, { m, agent: dev, agents: [dev], grill: null, onClearWith: async () => {}, onReply: () => {}, onCopy: () => {}, onJump: () => {} })));
}

test("the answers message is one line with its count, time, Save and Reply; an older one stays a bubble", async () => {
  const div = await row(answersMsg({ answered: 4, total: 5 }));
  const line = div.querySelector("[data-round-sent]")!;
  assert.match(line.textContent!, /^You sent round 1 ·, 4 of 5 answered\d/);
  assert.equal(line.querySelector("span[aria-hidden]")!.textContent, " ·");
  assert.equal(line.querySelector(".sr-only")!.textContent, ",");
  assert.ok(line.querySelector("time"));
  assert.deepEqual([...line.querySelectorAll("button")].map((b) => b.getAttribute("aria-label")), ["Save this message", "Reply to your message"]);
  assert.ok(!div.textContent!.includes("Answers to round"));

  const old = await row(answersMsg({}));
  assert.equal(old.querySelector("[data-round-sent]"), null);
  assert.match(old.textContent!, /Answers to round 1:/);
});
