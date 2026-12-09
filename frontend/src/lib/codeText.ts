/** The bit of a Markdown (hast) node a code block's copy button reads: text nodes and the elements around them. */
export type CodeNode = { type: string; value?: string; children?: CodeNode[] };

/** What a code block's copy button copies (#667): the block's text, without its language (only a class on the
 *  `code` element) and without the line break that closes every fenced block. */
export function codeText(node: CodeNode | undefined): string {
  const text = (n: CodeNode): string => (n.type === "text" ? n.value ?? "" : (n.children ?? []).map(text).join(""));
  return node ? text(node).replace(/\r?\n$/, "") : "";
}
