// Highlighted code in a chat reply (#1144): the code Component an agent placed with `show`, and every fenced block
// in a message's Markdown, drawn as one `code-block`.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h, type ReactNode } from "react";

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/", pretendToBeVisual: true });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event", "MouseEvent", "localStorage", "matchMedia"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });
const copied: string[] = [];
Object.defineProperty(globalThis.navigator, "clipboard", { value: { writeText: async (t: string) => void copied.push(t) }, configurable: true });

let vite: ViteDevServer;
let MessageRow: (p: object) => ReactNode;
let MemoryRouter: (p: object) => ReactNode;
let createRoot: typeof import("react-dom/client").createRoot;
before(async () => {
  ({ createRoot } = await import("react-dom/client"));
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
  ({ MessageRow } = await vite.ssrLoadModule("/src/pages/agents/Chat.tsx"));
  ({ MemoryRouter } = await vite.ssrLoadModule("/test/withRouter.ts"));
});
after(() => vite.close());

const dev = { id: "dev", name: "Loft Dev", avatar: { svg: "" }, role: "dev", project: "loft" };
const noop = () => {};

/** A reply whose text ends with each Component's text version, as the backend stores it. */
function reply(text: string, components: { name: string; data: object; text: string }[] = []) {
  const content = [text, ...components.map((c) => c.text)].filter(Boolean).join("\n\n");
  return { id: 1, agent_id: "dev", role: "assistant", kind: "text", content, meta: { components }, created_at: "2026-12-09T14:14:00Z" };
}

function draw(m: object) {
  const div = document.body.appendChild(document.createElement("div"));
  act(() => createRoot(div).render(h(MemoryRouter, null, h(MessageRow, { m, agent: dev, agents: [dev], grill: null, onClearWith: async () => {}, onReply: noop, onCopy: noop, onJump: noop }))));
  return div;
}

const RETRY = `// Retry a request with a growing delay.\nexport async function retry<T>(run: () => Promise<T>, tries = 3) {\n  throw new Error("unreachable");\n}`;
const lines = (n: number) => Array.from({ length: n }, (_, i) => `const line${i + 1} = ${i + 1};`).join("\n");
const copy = (div: Element) => div.querySelector<HTMLButtonElement>("button[aria-label='Copy code']")!;
const spans = (div: Element, cls: string) => [...div.querySelectorAll(`.${cls}`)].map((s) => s.textContent);

test("the code Component draws its file name, language, Copy and the highlighted code, not its text version", async () => {
  const div = draw(reply("The retry helper I added:", [{ name: "code", data: { file: "src/lib/retry.ts", language: "TypeScript", code: RETRY }, text: "TEXT VERSION" }]));
  assert.ok(!div.textContent!.includes("TEXT VERSION"));
  const block = div.querySelector(".code-block")!;
  const head = block.firstElementChild!;
  assert.equal(head.textContent, "src/lib/retry.tsTypeScriptCopy");
  assert.match(head.firstElementChild!.className, /truncate/, "a long file name truncates");
  const pre = block.querySelector("pre")!;
  assert.equal(pre.textContent, RETRY);
  assert.equal(pre.getAttribute("tabindex"), "0", "the scrolling area takes keyboard focus");
  assert.match(pre.className, /overflow-x-auto/);
  assert.match(pre.className, /whitespace-pre/, "lines never wrap");
  assert.deepEqual(spans(pre, "text-syntax-keyword").slice(0, 3), ["export", "async", "function"]);
  assert.deepEqual(spans(pre, "text-syntax-string"), ['"unreachable"']);
  assert.deepEqual(spans(pre, "text-syntax-number"), ["3"]);
  assert.deepEqual(spans(pre, "text-syntax-comment"), ["// Retry a request with a growing delay."]);
  assert.ok(spans(pre, "text-syntax-name").includes("Error"));

  const button = copy(div);
  assert.match(button.className, /msg-act/);
  assert.equal(button.querySelector("[aria-live]")!.textContent, "Copy");
  await act(async () => button.dispatchEvent(new MouseEvent("click", { bubbles: true })));
  assert.equal(copied.at(-1), RETRY);
  assert.equal(button.querySelector("[aria-live]")!.textContent, "Copied", "and it says so, announced");
});

test("a fenced Markdown block is the same code-block: its language, Copy, highlighted; inline code doesn't change", () => {
  const div = draw(reply("Run the migration, then check the count:\n\n```bash\npnpm db:migrate\npsql shop -c \"select 1\"\n```\n\nIt should print `0`."));
  const block = div.querySelector(".prose-chat .code-block")!;
  assert.equal(block.firstElementChild!.textContent, "bashCopy");
  assert.equal(block.querySelector("pre")!.textContent, 'pnpm db:migrate\npsql shop -c "select 1"', "without the fence's last newline");
  assert.deepEqual(spans(block, "text-syntax-string"), ['"select 1"']);
  const inline = [...div.querySelectorAll(".prose-chat code")].find((c) => !c.closest("pre"))!;
  assert.equal(inline.textContent, "0");
});

test("a block with no language has only Copy and stays plain; an unknown language keeps its label", () => {
  const plain = draw(reply("```\nx = 1\n```"));
  assert.equal(plain.querySelector(".code-block")!.firstElementChild!.textContent, "Copy");
  assert.equal(plain.querySelector(".code-block pre span"), null);
  const odd = draw(reply("```cobol\nMOVE 1 TO X.\n```"));
  assert.equal(odd.querySelector(".code-block")!.firstElementChild!.textContent, "cobolCopy");
  assert.equal(odd.querySelector(".code-block pre span"), null);
});

test("a long block shows 24 lines and a fade; Show all opens the rest in place, and Copy copies it all", async () => {
  const code = lines(86);
  const div = draw(reply("And the whole file:", [{ name: "code", data: { language: "ts", code }, text: "x" }]));
  const pre = div.querySelector(".code-block pre")!;
  assert.equal(pre.textContent!.split("\n").length, 24);
  assert.ok(div.querySelector(".code-block .bg-linear-to-t.from-ink-950"), "the last lines fade out");
  await act(async () => copy(div).dispatchEvent(new MouseEvent("click", { bubbles: true })));
  assert.equal(copied.at(-1), code);
  const more = [...div.querySelectorAll("button")].find((b) => b.textContent === "Show all 86 lines")!;
  act(() => more.dispatchEvent(new MouseEvent("click", { bubbles: true })));
  assert.equal(pre.textContent, code);
  assert.equal(document.activeElement, pre, "focus stays in the code");
  assert.equal(div.querySelector(".code-block .bg-linear-to-t"), null);
  assert.ok(![...div.querySelectorAll("button")].some((b) => b.textContent!.startsWith("Show all")), "no Show less");

  const short = draw(reply("", [{ name: "code", data: { language: "ts", code: lines(24) }, text: "x" }]));
  assert.ok(![...short.querySelectorAll("button")].some((b) => b.textContent!.startsWith("Show all")), "24 lines are all shown");
});

test("code data the web can't draw shows its text version, the code, as chat text", () => {
  const div = draw(reply("Here:", [{ name: "code", data: { code: 3 }, text: "```bash\nls\n```" }]));
  const blocks = div.querySelectorAll(".code-block");
  assert.equal(blocks.length, 1, "the text version is a fenced block, drawn as one");
  assert.equal(blocks[0].closest(".prose-chat") !== null, true);
  assert.equal(blocks[0].querySelector("pre")!.textContent, "ls");
});

test("the issue page, its comments and the grill's questions draw fenced blocks as the same code-block (MD_CODE)", async () => {
  const { MD_CODE } = await vite.ssrLoadModule("/src/pages/agents/Components.tsx");
  const { default: Markdown } = await vite.ssrLoadModule("react-markdown");
  const { default: remarkGfm } = await vite.ssrLoadModule("remark-gfm");
  const div = document.body.appendChild(document.createElement("div"));
  const md = "2. Which command? Run `npm i` first, then:\n\n```bash\nnpm run build && scp -r dist/ host:/srv\n```\n";
  act(() => createRoot(div).render(h(MemoryRouter, null, h("div", { className: "prose-chat" }, h(Markdown, { remarkPlugins: [remarkGfm], components: MD_CODE }, md)))));
  const blocks = div.querySelectorAll(".code-block");
  assert.equal(blocks.length, 1, "one for the fenced block, none for the inline `npm i`");
  assert.equal(blocks[0].firstElementChild!.textContent, "bashCopy");
  copied.length = 0;
  await act(async () => copy(div).click());
  assert.deepEqual(copied, ["npm run build && scp -r dist/ host:/srv"], "the code alone, without its language");
});
