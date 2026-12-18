import { useState, type ReactNode } from "react";
import { AlertCircle, FileText, Film, Loader2, X } from "lucide-react";
import type { Attachment } from "../lib/useDraft";
import { cx, fmtBytes } from "../lib/format";

/** An attached file as the chat shows it: its name and size, no preview. */
export function FileChip({ name, size, href, className, children, keepName }: { name: string; size?: number; href?: string; className?: string; children?: ReactNode; keepName?: boolean }) {
  const body = (
    <>
      <FileText className="size-4 shrink-0 text-fg-2" aria-hidden />
      <span className={cx("min-w-0 truncate text-[13px] text-fg", keepName && "max-w-[60%] shrink-0")}>{name}</span>
      {size !== undefined && <span className="shrink-0 font-mono text-[11px] text-fg-3">{fmtBytes(size)}</span>}
    </>
  );
  const cls = cx("flex h-10 max-w-[320px] items-center gap-2 rounded-xl border border-line bg-ink-950 px-3", className);
  return href ? (
    <a href={href} download={name} className={cx(cls, "hover:border-fg-3")} title={`Download ${name}`}>{body}</a>
  ) : (
    <div className={cls}>{body}{children}</div>
  );
}

/** `onMissing` fires when an uploaded image's file can't be loaded, e.g. a Draft's after the chat history was cleared. */
export function AttachmentTile({ a, onRemove, onMissing }: { a: Attachment; onRemove: () => void; onMissing: () => void }) {
  const [loaded, setLoaded] = useState(false);
  const busy = !a.file && !a.error;
  if (a.name !== undefined) {
    return (
      // A refused file says why on the chip itself: the type, the size or that it isn't text.
      <FileChip name={a.name} size={a.error ? undefined : a.size} keepName={!!a.error} className={cx(a.error && "border-bad/50", busy && "opacity-60")}>
        {busy && <Loader2 className="size-3.5 shrink-0 animate-spin text-fg-2" role="status" aria-label="Uploading file" />}
        {a.error && (
          <span className="flex min-w-0 items-center gap-1 text-[11px] text-bad" title={a.error}>
            <AlertCircle className="size-3.5 shrink-0" aria-hidden />
            <span className="truncate">{a.error}</span>
          </span>
        )}
        <button onClick={onRemove} aria-label={`Remove ${a.name}`} className="-mr-1 grid size-5 shrink-0 place-items-center rounded-full text-fg-2 hover:text-fg">
          <X className="size-3" />
        </button>
      </FileChip>
    );
  }
  return (
    <div
      className={cx("group relative size-24 overflow-hidden rounded-xl border bg-ink-950", a.error ? "border-bad/50" : "border-line")}
      title={a.error}
    >
      {a.video ? (
        <video
          src={a.preview}
          muted
          playsInline
          preload="metadata"
          aria-label="Attached video"
          onLoadedData={() => setLoaded(true)}
          onError={() => a.file && onMissing()}
          className={cx("size-full object-contain transition duration-300", loaded ? "opacity-100" : "opacity-0", busy && "opacity-40 blur-[1px]")}
        />
      ) : (
        <img
          src={a.preview}
          alt="Pasted image"
          onLoad={() => setLoaded(true)}
          onError={() => a.file && onMissing()}
          className={cx("size-full object-contain transition duration-300", loaded ? "opacity-100" : "opacity-0", busy && "opacity-40 blur-[1px]")}
        />
      )}
      {a.video && <Film className="absolute bottom-1 left-1 size-3.5 text-fg-2 drop-shadow" aria-hidden />}
      {busy && (
        <div className="absolute inset-0 grid place-items-center" role="status" aria-label={a.video ? "Uploading video" : "Uploading image"}>
          <Loader2 className="size-5 animate-spin text-fg-2" />
        </div>
      )}
      {a.error && (
        <div className="absolute inset-0 grid place-items-center bg-bad/10">
          <AlertCircle className="size-5 text-bad" />
        </div>
      )}
      <button
        onClick={onRemove}
        aria-label={a.video ? "Remove video" : "Remove image"}
        className="absolute right-1 top-1 grid size-5 place-items-center rounded-full bg-ink-950/80 text-fg-2 opacity-0 transition hover:text-fg focus-visible:opacity-100 group-hover:opacity-100 [@media(hover:none)]:opacity-100"
      >
        <X className="size-3" />
      </button>
    </div>
  );
}
