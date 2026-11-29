import {
  createContext,
  use,
  useEffect,
  useMemo,
  useState,
  useSyncExternalStore,
  type ClipboardEvent,
  type Dispatch,
  type DragEvent,
  type SetStateAction,
} from "react";
import { ACCEPT, attachmentCheck, pasteAsksTheShell, pictureOf, scopesToLetGo, uploadAttachments, type Assets, type PendingFile } from "../model/attachments";
import type { StoredQuestion } from "../model/types";
import type { Attachment } from "../protocol/generated/Attachment";
import type { ShellApi } from "../transport/shell";

/**
 * A picked file, checked: its key, the file, and what its chip shows. `preview` is the object URL
 * of a picture (`pictureOf`, not `none`) for its thumbnail, else null: made when it is picked,
 * let go when it is removed or sent (`clear`), kept while an upload failed.
 */
export type PendingEntry = PendingFile & { name: string; type: string; size: number; preview: string | null };

/** A picture's object URL, its blob typed by the checked type: an SVG picked with no type of its own is still drawn. */
function previewOf(file: File, type: string): string | null {
  return pictureOf(type) === "none" ? null : URL.createObjectURL(new Blob([file], { type }));
}

/** Lets go of the entries' object URLs. */
function letGo(entries: readonly PendingEntry[]): void {
  for (const { preview } of entries) {
    if (preview !== null) {
      URL.revokeObjectURL(preview);
    }
  }
}

/** What waits to be sent from one scope (`add`, `question:<id>`, `message:<item>`). */
export type ScopeFiles = {
  pending: readonly PendingEntry[];
  /** The keys uploaded so far while the scope uploads. */
  sent: ReadonlySet<string>;
  uploading: boolean;
  /** Why the last pick or upload failed; shown with the scope and in the banner. */
  error: string | null;
};

const NOTHING: ScopeFiles = { pending: [], sent: new Set(), uploading: false, error: null };

/** The desktop shell's read of the clipboard's picture: the one shell call a paste makes. */
export type ClipboardPort = Pick<ShellApi, "clipboardImage">;

/** The page's picked files by scope. */
export type PendingFiles = {
  assets: Assets;
  /** The shell to ask for a pasted picture the webview left out of the event; null in a remote tab. */
  clipboard: ClipboardPort | null;
  /** The scope's files as of this render. */
  of(scope: string): ScopeFiles;
  add(scope: string, files: readonly File[]): void;
  /**
   * Adds the clipboard's picture, read by the shell, as `add` adds a pasted file; no picture adds nothing and leaves
   * the error line as it is, a read that failed shows on it. Nothing without a shell, nor while the scope's read is in
   * flight; an answer that comes after the scope's upload began or it was cleared is dropped.
   */
  addClipboardImage(scope: string): Promise<void>;
  remove(scope: string, key: string): void;
  /** Forgets the scope's files once they went out. */
  clear(scope: string): void;
  /** Shows `message` with the scope and in the banner; null clears both. */
  showError(scope: string, message: string | null): void;
  /** Forgets the scope's error and leaves the banner as it is (an add dialog that opens again). */
  dropError(scope: string): void;
  /** Uploads the scope's files; the records, or null when it failed (the error shows) or the scope already uploads. */
  upload(scope: string): Promise<Attachment[] | null>;
  /** Clears each Question's scope whose Question no longer awaits an answer (`scopesToLetGo`), letting its URLs go. */
  letGoClosed(questions: readonly Pick<StoredQuestion, "id" | "status">[]): void;
};

type PendingFilesStore = Omit<PendingFiles, "of"> & {
  subscribe(listener: () => void): () => void;
  getSnapshot(): ReadonlyMap<string, ScopeFiles>;
};

/**
 * The picked files outside React: each change is read back at
 * once, so two picks in one tick (a paste, then a drop) both count against the eight-file cap,
 * and an upload sends what is picked when it starts.
 */
function createPendingFiles(assets: Assets, setNotice: Dispatch<SetStateAction<string | null>>, clipboard: ClipboardPort | null): PendingFilesStore {
  let scopes: ReadonlyMap<string, ScopeFiles> = new Map();
  let lastKey = 0;
  const listeners = new Set<() => void>();
  const of = (scope: string) => scopes.get(scope) ?? NOTHING;
  const patch = (scope: string, change: (files: ScopeFiles) => ScopeFiles) => {
    scopes = new Map(scopes).set(scope, change(of(scope)));
    for (const listener of listeners) {
      listener();
    }
  };

  function showError(scope: string, message: string | null) {
    const shown = of(scope).error;
    if (message !== null) {
      setNotice(message);
    } else if (shown !== null) {
      setNotice((notice) => (notice === shown ? null : notice));
    }
    patch(scope, (files) => ({ ...files, error: message }));
  }

  function add(scope: string, picked: readonly File[]) {
    const accepted: PendingEntry[] = [];
    const refused: string[] = [];
    for (const file of picked) {
      const check = attachmentCheck(file, of(scope).pending.length + accepted.length);
      if ("error" in check) {
        refused.push(check.error);
        continue;
      }
      lastKey += 1;
      accepted.push({ key: String(lastKey), file, name: file.name, type: check.type, size: file.size, preview: previewOf(file, check.type) });
    }
    patch(scope, (files) => ({ ...files, pending: [...files.pending, ...accepted] }));
    showError(scope, refused.length > 0 ? `Attachment not added: ${refused.join("; ")}` : null);
  }

  /**
   * Each scope's send count: a clear and an upload's start move it, so a clipboard read asked before either knows its
   * answer came too late (it would land in a send under way, or in the next field after one).
   */
  const sends = new Map<string, number>();
  const sendsOf = (scope: string) => sends.get(scope) ?? 0;
  const sent = (scope: string) => sends.set(scope, sendsOf(scope) + 1);
  /** The scopes whose clipboard read is in flight: a held Ctrl+V asks once, not once per key repeat. */
  const reading = new Set<string>();

  function clear(scope: string) {
    sent(scope);
    letGo(of(scope).pending);
    patch(scope, (files) => ({ ...files, pending: [] }));
    showError(scope, null);
  }

  return {
    assets,
    clipboard,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    getSnapshot: () => scopes,
    showError,
    dropError: (scope) => patch(scope, (files) => ({ ...files, error: null })),
    add,
    async addClipboardImage(scope) {
      if (clipboard === null || reading.has(scope)) {
        return;
      }
      reading.add(scope);
      const asked = sendsOf(scope);
      try {
        const image = await clipboard.clipboardImage();
        if (image !== null && sendsOf(scope) === asked) {
          add(scope, [image]);
        }
      } catch (error) {
        if (sendsOf(scope) === asked) {
          showError(scope, `Attachment not added: ${error instanceof Error ? error.message : "unknown error"}`);
        }
      } finally {
        reading.delete(scope);
      }
    },
    remove(scope, key) {
      letGo(of(scope).pending.filter((entry) => entry.key === key));
      patch(scope, (files) => ({ ...files, pending: files.pending.filter((entry) => entry.key !== key) }));
      showError(scope, null);
    },
    clear,
    letGoClosed(questions) {
      // Only a scope that holds files: a scope cleared already is not patched again, so no render follows.
      const holding = [...scopes].flatMap(([scope, files]) => (files.pending.length > 0 ? [scope] : []));
      for (const scope of scopesToLetGo(holding, questions)) {
        clear(scope);
      }
    },
    async upload(scope) {
      sent(scope);
      const { pending, uploading } = of(scope);
      if (pending.length === 0) {
        return [];
      }
      if (uploading) {
        return null;
      }
      patch(scope, (files) => ({ ...files, uploading: true, sent: new Set() }));
      showError(scope, null);
      try {
        return await uploadAttachments(assets, pending, (index) => {
          const key = pending[index]?.key;
          if (key !== undefined) {
            patch(scope, (files) => ({ ...files, sent: new Set(files.sent).add(key) }));
          }
        });
      } catch (error) {
        showError(scope, `Attachment not uploaded: ${error instanceof Error ? error.message : "unknown error"}`);
        return null;
      } finally {
        patch(scope, (files) => ({ ...files, uploading: false, sent: new Set() }));
      }
    },
  };
}

/**
 * The picked files of every scope, held above the cards and the dialog, as `useDrafts` holds the
 * answers: a card that leaves the column and comes back, or a dialog closed and opened again,
 * keeps its files. Keys count once across the page from 1.
 * `assets` and `setNotice` (the banner's) are the HUD's, made once; so is `clipboard`, the desktop's shell (null in a
 * remote tab), which a paste the webview left empty asks for the clipboard's picture.
 */
export function usePendingFiles(assets: Assets, setNotice: Dispatch<SetStateAction<string | null>>, clipboard: ClipboardPort | null): PendingFiles {
  const [store] = useState(() => createPendingFiles(assets, setNotice, clipboard));
  const scopes = useSyncExternalStore(store.subscribe, store.getSnapshot);
  return useMemo(() => ({ ...store, of: (scope: string) => scopes.get(scope) ?? NOTHING }), [store, scopes]);
}

/**
 * Lets go of the picked files (and their object URLs) of each Question that no longer awaits an
 * answer: answered on another device, dismissed, or gone from the state. Nothing would send them,
 * and the files outlive the card (`usePendingFiles`). Run for each new list of the Questions; null
 * before the first snapshot, which holds no list yet (not an empty one), lets go of nothing.
 */
export function useClosedQuestionsLetGo(pendingFiles: PendingFiles, questions: readonly Pick<StoredQuestion, "id" | "status">[] | null): void {
  const { letGoClosed } = pendingFiles;
  useEffect(() => {
    if (questions !== null) {
      letGoClosed(questions);
    }
  }, [letGoClosed, questions]);
}

/**
 * Keeps a file dropped outside a field from the webview: with Tauri's own drop handler off
 * (`dragDropEnabled: false`), an unprevented drop opens the file in the window, in place of the
 * HUD. A drag that carries files is refused everywhere but a field's box (`[data-attach-scope]`,
 * whose own handlers take it); dragged text keeps its default.
 */
export function useStrayFileGuard(): void {
  useEffect(() => {
    const guard = (event: globalThis.DragEvent) => {
      const isInField = event.target instanceof Element && event.target.closest("[data-attach-scope]") !== null;
      if (!isInField && [...(event.dataTransfer?.types ?? [])].includes("Files")) {
        event.preventDefault();
      }
    };
    window.addEventListener("dragover", guard);
    window.addEventListener("drop", guard);
    return () => {
      window.removeEventListener("dragover", guard);
      window.removeEventListener("drop", guard);
    };
  }, []);
}

/** The page's picked files, provided by the HUD around its columns and dialogs. */
export const PendingFilesContext = createContext<PendingFiles | null>(null);

function usePendingFilesContext(): PendingFiles {
  const pendingFiles = use(PendingFilesContext);
  if (pendingFiles === null) {
    throw new Error("useAttach is used outside the HUD");
  }
  return pendingFiles;
}

/** The asset store, for a component that shows stored attachments. */
export function useAssets(): Assets {
  return usePendingFilesContext().assets;
}

/** One scope's attachments, as its paperclip, chips and send read them. */
export type Attach = {
  scope: string;
  pending: readonly PendingEntry[];
  /** The keys uploaded so far while the scope uploads. */
  sent: ReadonlySet<string>;
  isUploading: boolean;
  error: string | null;
  add(files: FileList | readonly File[]): void;
  /** Removes a chip; the scope's paperclip takes the focus, as its Remove is gone. */
  remove(key: string): void;
  /** The records of the uploaded files, `[]` with none, or null when the upload failed (the error shows). */
  upload(): Promise<Attachment[] | null>;
  clear(): void;
  showError(message: string | null): void;
  dropError(): void;
  /** For the scope's `FilePicker`. */
  pickerProps: { accept: string; multiple: true; onFiles(files: File[]): void };
  /** For the field's box: dropped files are taken, dragged text drops into the field. */
  dropProps: { onDragOver(event: DragEvent): void; onDrop(event: DragEvent): void };
  /**
   * For the field's box: pasted files are taken, pasted text goes into the field, and a paste that carries nothing
   * (WebKitGTK's, with a picture on the clipboard) asks the shell for the clipboard's picture.
   */
  pasteProps: { onPaste(event: ClipboardEvent): void };
};

const carriesFiles = (event: DragEvent) => [...(event.dataTransfer?.types ?? [])].includes("Files");

/** The paperclip of `scope`: the one picker trigger the scope renders. */
function clipOf(scope: string): HTMLElement | null {
  return document.querySelector<HTMLElement>(`[data-action="pick-files"][data-scope="${CSS.escape(scope)}"]`);
}

/**
 * The attachments of `scope`: what is picked, the picker, paste and drop, the upload and the
 * error. The files live above the component (`usePendingFiles`), so they outlive it.
 */
export function useAttach(scope: string): Attach {
  const pendingFiles = usePendingFilesContext();
  const { pending, sent, uploading, error } = pendingFiles.of(scope);
  const add = (files: FileList | readonly File[]) => pendingFiles.add(scope, [...files]);
  return {
    scope,
    pending,
    sent,
    isUploading: uploading,
    error,
    add,
    remove(key) {
      pendingFiles.remove(scope, key);
      clipOf(scope)?.focus();
    },
    upload: () => pendingFiles.upload(scope),
    clear: () => pendingFiles.clear(scope),
    showError: (message) => pendingFiles.showError(scope, message),
    dropError: () => pendingFiles.dropError(scope),
    pickerProps: { accept: ACCEPT, multiple: true, onFiles: add },
    dropProps: {
      onDragOver(event) {
        if (carriesFiles(event)) {
          event.preventDefault();
        }
      },
      onDrop(event) {
        const files = [...(event.dataTransfer?.files ?? [])];
        if (files.length > 0) {
          event.preventDefault();
          add(files);
        }
      },
    },
    pasteProps: {
      onPaste(event) {
        const files = [...(event.clipboardData?.files ?? [])];
        if (files.length > 0) {
          event.preventDefault();
          add(files);
        } else if (pasteAsksTheShell(event.clipboardData, pendingFiles.clipboard !== null)) {
          void pendingFiles.addClipboardImage(scope);
        }
      },
    },
  };
}
