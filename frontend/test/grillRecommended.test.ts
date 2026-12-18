// A UI grill question's "Recommended:" line on a narrow card (#1180): it may ask for 14rem before Accept and Decide
// for me drop below it, but never more than the card has, and its text can shrink and wrap, so nothing sticks out at 320.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "localStorage", "matchMedia", "KeyboardEvent", "MessageEvent", "CustomEvent", "getComputedStyle"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
Object.assign(globalThis, { ResizeObserver: class { observe() {} disconnect() {} }, EventSource: class { addEventListener() {} removeEventListener() {} close() {} } });

let vite: ViteDevServer;
let GrillRound: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ GrillRound } = await vite.ssrLoadModule("/src/pages/agents/GrillRound.tsx"));
});
after(() => vite.close());

test("the Recommended line fits a narrow card and wraps, with its buttons beside or below it", async () => {
  const q = { id: "q1", text: "Which list?", kind: "free_text", options: [], recommendation: "The table, with the three numbers on top.", state: "open", accepted: false };
  const m = { id: 1, agent_id: "designer", role: "assistant", kind: "text", content: "**Round 1**", created_at: "2026-12-10T10:00:00Z", meta: { grill: { session_id: "s1", role: "round", round: 1, topic: "Refunds", questions: [q] } } };
  const session = { session_id: "s1", round: 1, state: "active", waiting: false, topic: "Refunds", questions: [q] };
  const div = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(div).render(h(GrillRound, { m, agentId: "designer", session })));

  const line = div.querySelector("[data-recommended]") as HTMLElement;
  assert.match(line.textContent ?? "", /Recommended: The table/);
  // Its least width is 14rem or the whole card, whichever is smaller: never a fixed 14rem a 320 card can't hold.
  assert.ok(line.classList.contains("min-w-[min(14rem,100%)]"), line.className);
  assert.ok(!line.classList.contains("min-w-[14rem]"), line.className);
  // The text can shrink below its longest word and break it.
  const text = line.lastElementChild as HTMLElement;
  assert.ok(text.classList.contains("min-w-0") && text.classList.contains("break-words"), text.className);
  // The row wraps, so Accept and Decide for me go under the text when they don't fit beside it.
  const row = line.parentElement as HTMLElement;
  assert.ok(row.classList.contains("flex-wrap"), row.className);
  assert.deepEqual([...row.querySelectorAll("button")].map((b) => b.textContent?.trim()), ["Accept", "Decide for me"]);
});
