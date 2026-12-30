/**
 * Previews on a grill question: one for the question and one per option, each an upload's name: an image, or an HTML
 * mockup (`.html`, sent apart so older clients never draw it as an image). The viewer shows a question's previews in
 * order, the question's first, so the user can flip between variants.
 */
export type Previewed = {
  preview?: string | null;
  html_preview?: string | null;
  options?: string[];
  option_previews?: (string | null)[];
  option_html_previews?: (string | null)[];
  preview_width?: number | null;
};

/** One preview in the viewer and what it shows. `option` is the option's label, or null for the question's own. */
export type PreviewItem = { file: string; option: string | null };

/** The width an HTML preview is laid out at when the agent gave none: a desktop page. */
export const DESIGN_WIDTH = 1440;

/** Whether a preview is an HTML mockup rather than an image. */
export const isHtml = (file: string) => file.endsWith(".html");

/** The width the question's HTML previews are designed at. */
export function previewWidth(q: Previewed): number {
  return q.preview_width || DESIGN_WIDTH;
}

/** The question's own preview, if it has one. */
export function questionPreview(q: Previewed): string | null {
  return q.preview || q.html_preview || null;
}

/** The preview of option `i`, if it has one. Older Loft versions send no `option_previews`. */
export function optionPreview(q: Previewed, i: number): string | null {
  return q.option_previews?.[i] || q.option_html_previews?.[i] || null;
}

/** Every preview of the question, the question's first, then the options' in their order. */
export function previewItems(q: Previewed): PreviewItem[] {
  const own = questionPreview(q);
  const out: PreviewItem[] = own ? [{ file: own, option: null }] : [];
  (q.options ?? []).forEach((o, i) => {
    const file = optionPreview(q, i);
    if (file) out.push({ file, option: o });
  });
  return out;
}

/** The index after moving `by` from `at` among `n` images, wrapping around. */
export function stepPreview(at: number, by: number, n: number): number {
  return n > 0 ? (((at + by) % n) + n) % n : 0;
}
