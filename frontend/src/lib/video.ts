// Videos in the chat: which files can be attached, and how they read once sent.

/** Videos go up as they are; the backend sends the agent frames of them. */
export const VIDEO_TYPES = ["video/mp4", "video/quicktime", "video/webm"];
export const MAX_VIDEO_BYTES = 200_000_000;

/** An upload's stored name (`<uuid>.<ext>`) is a video's. */
export const isVideo = (file: string) => /\.(mp4|mov|webm)$/.test(file);

/** An attached file's limit (the backend's too). */
export const MAX_FILE_BYTES = 10_000_000;

/** A file name's extension, lowercase; "" when it has none. */
export const extOf = (name = "") => {
  const i = name.lastIndexOf(".");
  return i > 0 ? name.slice(i + 1).toLowerCase() : "";
};

/** Whether `f` goes as an attached file (its extension is one of Settings' `types`) rather than an image or video. */
export const isFile = (f: { name?: string }, types: string[]) => types.includes(extOf(f.name));

/** File types as typed in Settings ("csv, .MD yaml"): each extension once, lowercase, without its dot. */
export const parseTypes = (text: string) => [...new Set(text.split(/[\s,]+/).map((t) => t.replace(/^\.+/, "").toLowerCase()).filter(Boolean))];

/** The attach picker's `accept`: images, videos, and the file types Settings allows. */
export const pickerAccept = (types: string[]) =>
  ["image/png", "image/jpeg", "image/gif", "image/webp", ...VIDEO_TYPES, ...types.map((t) => `.${t}`)].join(",");

/** Which of `all` can be attached: images, with `videos` MP4, MOV and WebM up to MAX_VIDEO_BYTES, and files of the
 * `types` Settings allows up to MAX_FILE_BYTES. */
export function attachable<F extends { type: string; size: number; name?: string }>(all: F[], videos: boolean, types: string[] = []) {
  const video = (f: { type: string }) => videos && VIDEO_TYPES.includes(f.type);
  const ok = all.filter((f) => isFile(f, types) ? f.size <= MAX_FILE_BYTES : f.type.startsWith("image/") || (video(f) && f.size <= MAX_VIDEO_BYTES));
  const list = types.map((t) => `.${t}`).join(", ");
  const why = ok.length === all.length ? null
    : all.some((f) => isFile(f, types) && f.size > MAX_FILE_BYTES) ? "Files can be up to 10 MB."
    : all.some((f) => video(f) && f.size > MAX_VIDEO_BYTES) ? "Videos can be up to 200 MB."
    : types.length ? `Only images, MP4, MOV or WebM videos and ${list} files can be attached. Settings → General → Chat adds file types.`
    : videos ? "Only images and MP4, MOV or WebM videos can be attached." : "Only images can be attached.";
  return { ok, why };
}
