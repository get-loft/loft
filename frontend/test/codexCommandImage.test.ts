// The chat's message box, in jsdom against a fake API: a command sent with a pasted image and an
// attached file, picked in the middle of a message or typed first.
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
  ...["/clear", "/compact", "/loop", "/schedule", "/model", "/status", "/grill"].map((name) => ({ name, description: `Loft's ${name}`, tag: "loft", reason: null })),
];
const LOG = { file: "2f1c4a8e-1d7b-4c43-9a43-0f6f0d7c1a11.log", name: "build.log", size: 1200 };
let sent: { text: string; images: string[] }[] = [];
/** What Loft was asked to run: each other POST's path under the agent, with its body. */
let ran: [string, unknown][] = [];
/** While set, what Loft was asked to run isn't answered until it resolves. */
let held: Promise<void> | null = null;
globalThis.fetch = (async (url: string, init?: RequestInit) => {
  if (init?.method === "POST" && url.endsWith("/messages")) sent.push(JSON.parse(init.body as string));
  else if (init?.method === "POST" && url.includes("a1/")) ran.push([url.split("a1/")[1], init.body ? JSON.parse(init.body as string) : null]);
  if (held && /\/(reset-session|compact)$/.test(url)) await held;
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

/** Opens the chat with `draft` in the message box and runs `use` on it: what was sent and run, what is left in the box
 *  and the page's text. */
async function chat(harness: string, draft: object, use: (div: HTMLElement, box: HTMLTextAreaElement, enter: () => Promise<void>) => Promise<void>) {
  sent = [];
  ran = [];
  localStorage.setItem("loft:draft:a1", JSON.stringify(draft));
  const div = document.body.appendChild(document.createElement("div"));
  const root = createRoot(div);
  const agent = {
    id: "a1", name: "Worker", harness, model: "", effort: "", project: "", projects: [], group: "", role: "", queued: [],
    status: "idle", status_text: "", session_id: "s1", total_cost_usd: 0, session_cost_usd: 0, avatar: { svg: "", seed: "a" },
  };
  act(() => root.render(h(MemoryRouter as any, null, h(Chat as any, { agent, agents: [agent], messages: [], perms: new Map(), prs: [], grill: null }))));
  const box = div.querySelector("textarea")!;
  const enter = () => act(async () => void box.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true })));
  await use(div, box, enter);
  await settle();
  const text = div.textContent!;
  const { text: words = "", images = [], files = [] } = JSON.parse(localStorage.getItem("loft:draft:a1") ?? "{}");
  act(() => root.unmount());
  localStorage.clear();
  return { sent: sent.map(({ text, images }) => ({ text, images })), ran, left: { text: words, images, files }, text };
}

/** Sends what is in the box, once the commands have loaded. */
async function send(_div: HTMLElement, _box: HTMLElement, enter: () => Promise<void>) {
  await settle();
  await enter();
}

/** Picks `command`, typed in part as `typed`, from the menu after `words`, with an image attached, then sends. */
const pickAndSend = (harness: string, typed: string, command: string, words = "look here", files: object[] = []) =>
  chat(harness, { text: `${words} ${typed}`, images: ["shot.png"], files }, async (div, box, enter) => {
    // The caret at the end of the /word opens the menu. The first Enter picks the command, the second sends.
    await act(async () => {
      box.setSelectionRange(box.value.length, box.value.length);
      box.dispatchEvent(new dom.window.Event("select", { bubbles: true }));
    });
    const { description } = COMMANDS.find((c) => c.name === command)!;
    await until("the menu opens", () => div.textContent!.includes(description));
    await enter();
    await until("the command is picked", () => box.value === `${words} ${command}`);
    await enter();
  });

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

for (const [who, harness] of [["Codex", "codex"], ["Claude Code", ""]]) {
  const kept = (text: string) => ({ text, images: ["shot.png"], files: [LOG] });

  test(`on ${who}, one of Loft's commands picked mid-message leaves the image, the file and the words it doesn't use`, async () => {
    for (const [words, command, run, left] of [
      ["look here", "/status", ["command", { name: "status", arg: "look here" }], "look here"],
      ["look here", "/clear", ["reset-session", null], "look here"],
      ["opus", "/model", ["command", { name: "model", arg: "opus" }], ""],
      ["10m check this", "/loop", ["loop", { interval: "10m", prompt: "check this" }], ""],
      ["tomorrow 9:00 run it", "/schedule", ["schedules", { text: "tomorrow 9:00 run it" }], ""],
    ] as const) {
      const r = await pickAndSend(harness, command.slice(0, -1), command, words, [LOG]);
      assert.deepEqual([r.sent, r.ran, r.left], [[], [run], kept(left)], command);
    }
  });

  test(`on ${who}, one of Loft's commands sent alone leaves the image and the file`, async () => {
    const r = await chat(harness, kept("/status "), send);
    assert.deepEqual([r.sent, r.ran, r.left], [[], [["command", { name: "status", arg: "" }]], kept("")]);
  });
}

test("one of Claude Code's own commands, and a message with none, go with the image and the file", async () => {
  for (const text of ["/tidy the api", "look here"]) {
    const r = await chat("", { text, images: ["shot.png"], files: [LOG] }, send);
    assert.deepEqual([r.sent, r.ran, r.left], [[{ text, images: ["shot.png"] }], [], { text: "", images: [], files: [] }], text);
  }
});

/** Clicks the Clear context button, or Compact in the context size's menu. */
async function press(div: HTMLElement, button: string) {
  const click = (el: HTMLElement) => act(async () => el.click());
  if (button === "Clear context") return click(div.querySelector<HTMLElement>('[aria-label="Clear context"]')!);
  await click([...div.querySelectorAll<HTMLElement>('[aria-haspopup="menu"]')].find((b) => b.textContent!.startsWith("context"))!);
  await click([...div.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((b) => b.textContent!.startsWith("Compact"))!);
}

for (const [button, path] of [["Clear context", "reset-session"], ["Compact", "compact"]]) {
  test(`the ${button} button leaves what is in the message box`, async () => {
    const draft = { text: "half a thought", images: ["shot.png"], files: [LOG] };
    const r = await chat("", draft, (div) => press(div, button));
    assert.deepEqual([r.ran.map(([p]) => p), r.left], [[path], draft]);
  });

  /** Presses the button, runs `use` while Loft hasn't answered, then lets it answer. */
  const whileHeld = (use: (box: HTMLTextAreaElement, enter: () => Promise<void>) => Promise<void>) =>
    chat("", { text: "hello" }, async (div, box, enter) => {
      let answer = () => {};
      held = new Promise((r) => (answer = r));
      try {
        await press(div, button);
        await use(box, enter);
        await settle();
        assert.deepEqual(ran.map(([p]) => p), [path], "asked, not answered yet");
      } finally {
        held = null;
        await act(async () => answer());
      }
    });

  test(`words typed while the ${button} button's request runs stay`, async () => {
    const r = await whileHeld((box) => act(async () => {
      Object.getOwnPropertyDescriptor(dom.window.HTMLTextAreaElement.prototype, "value")!.set!.call(box, "typed while it ran");
      box.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
    }));
    assert.equal(r.left.text, "typed while it ran");
  });

  test(`a message sent while the ${button} button's request runs doesn't come back in the box`, async () => {
    const r = await whileHeld((_box, enter) => enter());
    assert.deepEqual([r.sent, r.left.text], [[{ text: "hello", images: [] }], ""]);
  });
}

test("an empty chat doesn't say an agent on Codex asks first", async () => {
  const codex = await chat("codex", {}, async () => {});
  assert.match(codex.text, /runs on Codex, which never asks for permission/);
  assert.doesNotMatch(codex.text, /asks you before/);
  assert.match((await chat("claude", {}, async () => {})).text, /asks you before it uses anything it hasn't been granted/);
});
