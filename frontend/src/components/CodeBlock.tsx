import type { ComponentProps } from "react";
import type { Components, ExtraProps } from "react-markdown";
import { Check, Copy } from "lucide-react";
import { codeText } from "../lib/codeText";
import { useCopied } from "../lib/useCopied";
import { Tip } from "./HoverTip";

/** A Markdown code block with DESIGN.md's `code-copy` button (#667), the `pre` of every Markdown renderer
 *  but the chat's (and Saved's), which draw DESIGN.md's `code-block` with its own Copy. The button
 *  sits on the block's top-right corner, outside the `pre` that scrolls, so it stays there while a wide block scrolls
 *  sideways: shown on hover or focus on the desktop, always on a phone. A refused clipboard changes nothing. */
export function CodeBlock({ node, ...rest }: ComponentProps<"pre"> & ExtraProps) {
  const [copied, copy] = useCopied();
  const label = copied ? "Copied" : "Copy code";
  return (
    <div className="copy-block group/code">
      <pre {...rest} />
      <Tip name={label} className="code-copy-slot">
        <button type="button" aria-label={label} className="code-copy hit-44" onClick={() => copy(codeText(node)).catch(() => {})}>
          {copied ? <Check className="size-3.5 text-good" aria-hidden /> : <Copy className="size-3.5" aria-hidden />}
        </button>
      </Tip>
    </div>
  );
}

/** The Markdown components of a renderer that needs nothing else: code blocks with their copy button. */
export const CODE_BLOCKS: Components = { pre: CodeBlock };
