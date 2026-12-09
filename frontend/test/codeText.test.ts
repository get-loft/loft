// The copy button of Markdown code blocks (#667): what it copies, and which blocks get one.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { act, createElement as h } from "react";
import { codeText } from "../src/lib/codeText.ts";

test("a code block copies its text, without the language and the closing line break", () => {
  // react-markdown's `pre` node for ```bash\nnpm i\nnpm run build\n```: the language is only a class on `code`.
  const pre = { type: "element", children: [{ type: "element", properties: { className: ["language-bash"] }, children: [{ type: "text", value: "npm i\nnpm run build\n" }] }] };
  assert.equal(codeText(pre), "npm i\nnpm run build");
  // Only the one closing break goes: a blank last line the author wrote stays, and so do inner spaces.
  assert.equal(codeText({ type: "element", children: [{ type: "text", value: "  a  \n\n" }] }), "  a  \n");
  assert.equal(codeText({ type: "element", children: [{ type: "text", value: "a\r\n" }] }), "a");
  // Highlighted code nests spans; their text joins in order.
  assert.equal(codeText({ type: "element", children: [{ type: "element", children: [{ type: "text", value: "git " }, { type: "element", children: [{ type: "text", value: "push" }] }, { type: "comment", value: "x" }, { type: "text", value: "\n" }] }] }), "git push");
  assert.equal(codeText({ type: "element", children: [] }), "");
  assert.equal(codeText(undefined), "");
});

const dom = new JSDOM("<!doctype html><body></body>", { url: "http://localhost/" });
Object.assign(globalThis, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true });
for (const k of ["HTMLElement", "Node", "Event"]) Object.assign(globalThis, { [k]: (dom.window as any)[k] });

let vite: ViteDevServer;
before(async () => {
  vite = await createServer({ logLevel: "silent", appType: "custom", server: { middlewareMode: true, hmr: false } });
});
after(() => vite.close());

test("only fenced code blocks get the button, and a click copies the block and shows Copied", async () => {
  const copied: string[] = [];
  Object.defineProperty(globalThis.navigator, "clipboard", { configurable: true, value: { writeText: async (t: string) => void copied.push(t) } });
  const { createRoot } = await import("react-dom/client");
  const { default: Markdown } = await vite.ssrLoadModule("react-markdown");
  const { default: remarkGfm } = await vite.ssrLoadModule("remark-gfm");
  const { CODE_BLOCKS } = await vite.ssrLoadModule("/src/components/CodeBlock.tsx");
  const div = document.body.appendChild(document.createElement("div"));
  const md = "Run `npm i` first, then:\n\n```bash\nnpm run build && scp -r dist/ host:/srv\n```\n\nand\n\n```\nopen https://example.dev\n```\n";
  const root = createRoot(div);
  await act(async () => root.render(h(Markdown, { remarkPlugins: [remarkGfm], components: CODE_BLOCKS }, md)));

  const buttons = [...div.querySelectorAll<HTMLButtonElement>("button.code-copy")];
  assert.equal(buttons.length, 2, "one per fenced block, none for the inline `npm i`");
  // The button sits beside the `pre` that scrolls, not inside it.
  assert.ok(buttons.every((b) => !b.closest("pre") && b.closest(".copy-block")?.querySelector(":scope > pre")));
  assert.equal(buttons[0].getAttribute("aria-label"), "Copy code");

  await act(async () => buttons[0].click());
  assert.deepEqual(copied, ["npm run build && scp -r dist/ host:/srv"]);
  assert.equal(buttons[0].getAttribute("aria-label"), "Copied");
  assert.equal(buttons[1].getAttribute("aria-label"), "Copy code");
  await act(async () => root.unmount());
});
