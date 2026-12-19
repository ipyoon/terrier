// Live link between the form editor and its popped-out preview window.
// Both pages are on the same origin, so a BroadcastChannel carries the draft without saving it to the server.
import type { FileFields, Form } from "./form-editor";

export type PreviewMessage =
  // Editor -> preview: the current, possibly unsaved, form. The application form has no settings of its own.
  | {
      type: "draft";
      form: Form;
      fileRules: FileFields;
      settings?: { title: string; description: string };
    }
  // Preview -> editor: a newly opened preview asks for the current draft.
  | { type: "hello" }
  // Editor -> preview: the editor page closed; keep showing the last draft.
  | { type: "closed" };

export function openPreviewChannel(slug: string, onMessage: (message: PreviewMessage) => void) {
  const channel = new BroadcastChannel(`terrier-form-preview:${slug}`);
  channel.addEventListener("message", (event: MessageEvent<PreviewMessage>) => {
    onMessage(event.data);
  });

  return {
    send: (message: PreviewMessage) => {
      // oxlint-disable-next-line unicorn/require-post-message-target-origin -- BroadcastChannel.postMessage has no target origin; it only reaches same-origin pages.
      channel.postMessage(message);
    },
    close: () => {
      channel.close();
    },
  };
}

export function previewWindowName(slug: string) {
  return `terrier-form-preview-${slug}`;
}
