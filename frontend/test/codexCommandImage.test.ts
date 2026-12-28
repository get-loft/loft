// The chat's message box, in jsdom against a fake API: a command picked in the middle of a message with a pasted image.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, location: dom.window.location, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "CustomEvent", "localStorage", "getComputedStyle", "requestAnimationFrame", "cancelAnimationFrame"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
for (const k of ["ResizeObserver", "IntersectionObserver", "EventSource"]) Object.assign(globalThis, { [k]: class { observe() {} unobserve() {} disconnect() {} close() {} addEventListener() {} removeEventListener() {} } });
dom.window.matchMedia = (() => ({ matches: false, addEventListener() {}, removeEventListener() {} })) as any;

const COMMANDS = [
  { name: "/tidy", description: "Tidy the imports", tag: "passthrough", reason: null },
  { name: "/vim", description: "Toggle Vim mode", tag: "terminal", reason: "It runs only in its own terminal app." },
];
let sent: { text: string; images: string[] }[] = [];
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  if (init?.method === "POST" && url.endsWith("/messages")) sent.push(JSON.parse(init.body as string));
  return new Response(JSON.stringify(url.endsWith("/commands") ? COMMANDS : url.endsWith("/messages") ? { ok: true, queued: false } : url.endsWith("/harnesses") ? [] : null), { status: 200 });
}) as typeof fetch;

let vite: ViteDevServer;
let Chat: (p: object) => ReactNode;
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ Chat } = await vite.ssrLoadModule("/src/pages/agents/Chat.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const settle = () => act(() => new Promise((r) => setTimeout(r, 50)));
/** Waits, 5 seconds at most, until `ok`. */
async function until(what: string, ok: () => boolean) {
  for (let i = 0; i < 100 && !ok(); i++) await settle();
  assert.ok(ok(), what);
}

/** Picks `command`, typed in part as `typed`, from the menu mid-message with an image attached, then sends: what was
 *  sent and the page's text. */
async function pickAndSend(harness: string, typed: string, command: string) {
  sent = [];
  localStorage.setItem("loft:draft:a1", JSON.stringify({ text: `look here ${typed}`, images: ["shot.png"] }));
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  const agent = {
    id: "a1", name: "Worker", harness, model: "", effort: "", project: "", projects: [], group: "", role: "", queued: [],
    status: "idle", status_text: "", total_cost_usd: 0, session_cost_usd: 0, avatar: { svg: "", seed: "a" },
  };
  act(() => root.render(h(MemoryRouter as any, null, h(Chat as any, { agent, agents: [agent], messages: [], perms: new Map(), prs: [], grill: null }))));
  const box = div.querySelector("textarea")!;
  const enter = () => act(async () => void box.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true })));
  // The caret at the end of the /word opens the menu. The first Enter picks the command, the second sends.
  await act(async () => {
    box.setSelectionRange(box.value.length, box.value.length);
    box.dispatchEvent(new dom.window.Event("select", { bubbles: true }));
  });
  const { description } = COMMANDS.find((c) => c.name === command)!;
  await until("the menu opens", () => div.textContent!.includes(description));
  await enter();
  await until("the command is picked", () => box.value === `look here ${command}`);
  await enter();
  await settle();
  const text = div.textContent!;
  act(() => root.unmount());
  localStorage.clear();
  return { sent: sent.map(({ text, images }) => ({ text, images })), text };
}

test("on Codex, a command picked mid-message goes first with the image, as it does without one", async () => {
  assert.deepEqual((await pickAndSend("codex", "/ti", "/tidy")).sent, [{ text: "/tidy look here", images: ["shot.png"] }]);
});

test("on Codex, a terminal-only command picked mid-message with an image says why it can't run, and nothing is sent", async () => {
  const { sent, text } = await pickAndSend("codex", "/vi", "/vim");
  assert.deepEqual(sent, []);
  assert.ok(text.includes("It runs only in its own terminal app."), text);
});

test("on Claude Code, the message goes as typed, with the image", async () => {
  assert.deepEqual((await pickAndSend("", "/ti", "/tidy")).sent, [{ text: "look here /tidy", images: ["shot.png"] }]);
});
