import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, type AttachedFile } from "./api";
import { DRAFT_SET, loadDraft, saveDraft, type Draft } from "./draft";
import { isVideo } from "./video";
import type { Quote } from "./reply";

/** A pasted image (or attached video): shown at once from `preview`, sendable once uploaded (`file`). An attached
 * file has its `name` and `size` instead, and no preview. */
export type Attachment = { key: string; preview: string; file?: string; error?: string; video?: boolean; name?: string; size?: number };

/** A Draft's images and videos, already uploaded: they preview from the server. */
export const draftImages = (agent: string, files: string[]): Attachment[] =>
  files.map((file) => ({ key: file, preview: api.uploadUrl(agent, file), file, video: isVideo(file) }));

/** A Draft's images, videos and attached files. */
const draftAttachments = (agent: string, d: Draft): Attachment[] => [
  ...draftImages(agent, d.images),
  ...(d.files ?? []).map(({ file, name, size }) => ({ key: file, preview: "", file, name, size })),
];

/** The composer's state, kept as the shown agent's Draft: loaded when the agent is shown, saved on every change. */
export function useDraft(agent: string) {
  const [initial] = useState(() => loadDraft(agent));
  const [text, setText] = useState(initial.text);
  const [attachments, setAttachments] = useState<Attachment[]>(() => draftAttachments(agent, initial));
  const [taskId, setTaskId] = useState<string | null>(initial.task);
  const [reply, setReply] = useState<Quote | null>(initial.reply);
  const showDraft = (id: string, d: Draft) => {
    setText(d.text);
    setTaskId(d.task);
    setReply(d.reply);
    setAttachments((a) => (a.forEach((x) => URL.revokeObjectURL(x.preview)), draftAttachments(id, d)));
  };
  // On a switch the new agent's Draft is swapped in before anything renders or saves,
  // so one agent's text never lands in another's. Uploads still running for the old agent are dropped.
  const [draftFor, setDraftFor] = useState(agent);
  if (draftFor !== agent) {
    setDraftFor(agent);
    showDraft(agent, loadDraft(agent));
  }
  const shown = useRef(agent);
  useLayoutEffect(() => {
    shown.current = agent;
  }, [agent]);
  // Commands finish after an await, maybe with another agent on screen: they change the Draft of the agent they ran for.
  const putDraft = (id: string, d: Draft) => {
    saveDraft(id, d);
    if (shown.current === id) showDraft(id, d);
  };
  // After a command: `left`, the words it didn't use, is the text, and what's attached stays, uploads still running too.
  const putText = (id: string, left: string) => {
    if (shown.current === id) setText(left);
    else saveDraft(id, { ...loadDraft(id), text: left });
  };

  const images = attachments.flatMap((a) => (a.file && a.name === undefined ? [a.file] : []));
  const files: AttachedFile[] = attachments.flatMap((a) => (a.file && a.name !== undefined ? [{ file: a.file, name: a.name, size: a.size ?? 0 }] : []));
  // Every change is saved as this agent's Draft; an emptied composer deletes it.
  const imageList = images.join("\n");
  const fileList = JSON.stringify(files);
  useEffect(() => {
    saveDraft(agent, { text, images: imageList ? imageList.split("\n") : [], task: taskId, reply, files: JSON.parse(fileList) });
  }, [agent, text, imageList, fileList, taskId, reply]);

  // Another part of the page (Talk's Edit in chat) changed this agent's saved Draft: show it.
  useEffect(() => {
    const onSet = (e: Event) => {
      if ((e as CustomEvent<string>).detail === shown.current) showDraft(shown.current, loadDraft(shown.current));
    };
    window.addEventListener(DRAFT_SET, onSet);
    return () => window.removeEventListener(DRAFT_SET, onSet);
  }, []);

  // Also drops a Draft's image whose file is gone (the chat history was cleared): it can't be shown or sent.
  const removeImage = (key: string) =>
    setAttachments((a) => a.filter((x) => (x.key === key ? (URL.revokeObjectURL(x.preview), false) : true)));

  return { text, setText, attachments, setAttachments, images, files, taskId, setTaskId, reply, setReply, putDraft, putText, removeImage };
}
