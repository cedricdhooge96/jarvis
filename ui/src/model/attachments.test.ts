import { describe, expect, test } from "vitest";
import type { AssetId } from "../protocol/generated/AssetId";
import type { AssetMeta } from "../protocol/generated/AssetMeta";
import type { Attachment } from "../protocol/generated/Attachment";
import {
  ACCEPT,
  attachmentView,
  MAX_ATTACHMENTS,
  attachmentCheck,
  formatSize,
  newAssetId,
  pasteAsksTheShell,
  pictureOf,
  safeName,
  scopesToLetGo,
  thumbnailOf,
  uploadAttachments,
  type AssetPort,
  type PendingFile,
} from "./attachments";

const MIB = 1024 * 1024;

/** What `attachmentCheck` reads of a file: a name, a size and a type. */
function fileOf(name: string, size: number, type = "") {
  return { name, size, type };
}

/** A real file of `size` bytes, for the upload (it reads the bytes). */
function pendingOf(name: string, size: number, key = name): PendingFile {
  return { key, file: new File([new Uint8Array(size)], name) };
}

/** A port that stores what it is given and echoes the meta back as the attachment. */
function fakePort(overrides: Partial<AssetPort> = {}): AssetPort & { puts: [AssetMeta, number][]; removed: AssetId[] } {
  const puts: [AssetMeta, number][] = [];
  const removed: AssetId[] = [];
  return {
    puts,
    removed,
    put: async (meta, bytes) => {
      puts.push([meta, bytes.length]);
      return { ...meta, sizeBytes: bytes.length };
    },
    remove: async (id) => {
      removed.push(id);
    },
    ...overrides,
  };
}

describe("attachmentCheck", () => {
  test("accepts the listed types by their extension", () => {
    const cases = {
      "shot.png": "image/png",
      "shot.JPG": "image/jpeg",
      "shot.jpeg": "image/jpeg",
      "anim.gif": "image/gif",
      "shot.webp": "image/webp",
      "icon.svg": "image/svg+xml",
      "spec.pdf": "application/pdf",
      "notes.txt": "text/plain",
      "notes.md": "text/markdown",
      "rows.csv": "text/csv",
      "data.json": "application/json",
    };
    for (const [name, type] of Object.entries(cases)) {
      expect(attachmentCheck(fileOf(name, 10, "application/vnd.ms-excel"), 0), name).toEqual({ type });
    }
  });

  test("names a pasted image by its type when it has no extension", () => {
    expect(attachmentCheck(fileOf("image", 10, "image/png"), 0)).toEqual({ type: "image/png" });
  });

  test("refuses another type", () => {
    expect(attachmentCheck(fileOf("tool.zip", 10), 0)).toEqual({ error: "tool.zip: this type is not accepted" });
  });

  test("refuses a file over 20 MiB, or an SVG over 2 MiB", () => {
    expect(attachmentCheck(fileOf("big.pdf", 20 * MIB + 1), 0)).toEqual({ error: "big.pdf is larger than 20 MiB" });
    expect(attachmentCheck(fileOf("ok.pdf", 20 * MIB), 0)).toEqual({ type: "application/pdf" });
    expect(attachmentCheck(fileOf("big.svg", 2 * MIB + 1), 0)).toEqual({ error: "big.svg is larger than 2 MiB" });
  });

  test("refuses an empty file", () => {
    expect(attachmentCheck(fileOf("empty.txt", 0), 0)).toEqual({ error: "empty.txt is empty" });
  });

  test("refuses a ninth file", () => {
    expect(MAX_ATTACHMENTS).toBe(8);
    expect(attachmentCheck(fileOf("ninth.png", 10), 8)).toEqual({ error: "ninth.png: at most 8 files" });
  });
});

test("the file picker offers the attachable file types, by extension", () => {
  expect(ACCEPT).toBe(".png,.jpg,.jpeg,.gif,.webp,.svg,.pdf,.txt,.md,.csv,.json");
});

describe("attachmentView", () => {
  test("shows an accepted image by its own type, an SVG as an image without a link, and anything else as a download", () => {
    expect(attachmentView("image/png")).toEqual({ kind: "image", blobType: "image/png" });
    expect(attachmentView("IMAGE/JPEG; charset=binary")).toEqual({ kind: "image", blobType: "image/jpeg" });
    expect(attachmentView("image/svg+xml")).toEqual({ kind: "svg", blobType: "image/svg+xml" });
    expect(attachmentView("Image/SVG+XML; charset=utf-8")).toEqual({ kind: "svg", blobType: "image/svg+xml" });
    // A type the HUD does not accept, or one a page could run in, is a download, never rendered.
    for (const other of ["application/pdf", "text/html", "image/tiff", ""]) {
      expect(attachmentView(other)).toEqual({ kind: "file", blobType: "application/octet-stream" });
    }
  });
});

describe("scopesToLetGo", () => {
  test("a Question's scope is let go once its Question no longer awaits an answer; the add dialog's and a message's never", () => {
    const questions = [
      { id: "q-open", status: "open" },
      { id: "q-waiting", status: "waiting" },
      { id: "q-answered", status: "answered" },
      { id: "q-dismissed", status: "dismissed" },
    ] as const;
    const scopes = ["add", "message:acme-demo-101", "question:q-open", "question:q-waiting", "question:q-answered", "question:q-dismissed", "question:q-gone"];

    expect(scopesToLetGo(scopes, questions)).toEqual(["question:q-answered", "question:q-dismissed", "question:q-gone"]);
    expect(scopesToLetGo(["add"], [])).toEqual([]);
  });
});

describe("thumbnailOf", () => {
  test("a raster image's thumbnail opens the viewer only once it is ready (its bytes there, not uploading); else it is still", () => {
    expect(thumbnailOf("image/png", true)).toBe("viewer");
    // Its bytes on their way, or uploading: a viewer opened then could be taken away under the user.
    expect(thumbnailOf("image/png", false)).toBe("still");
    for (const ready of [true, false]) {
      expect(thumbnailOf("image/svg+xml", ready)).toBe("still");
      expect(thumbnailOf("application/pdf", ready)).toBe("none");
    }
  });
});

describe("pictureOf", () => {
  test("a raster image opens in the viewer, an SVG is a still thumbnail only, and any other file has no picture", () => {
    for (const raster of ["image/png", "image/jpeg", "image/gif", "IMAGE/WEBP; charset=binary"]) {
      expect(pictureOf(raster)).toBe("viewer");
    }
    // An SVG shows as an `<img>`, which runs no script, but never opens on its own.
    expect(pictureOf("image/svg+xml")).toBe("still");
    expect(pictureOf("Image/SVG+XML; charset=utf-8")).toBe("still");
    for (const other of ["application/pdf", "text/html", "image/tiff", ""]) {
      expect(pictureOf(other)).toBe("none");
    }
  });
});

describe("newAssetId", () => {
  test("newAssetId is 32 lowercase hex characters", () => {
    // Every byte, low and high, as two lowercase hex digits: never a Windows device name (CON, NUL, COM1, …).
    const bytes = (fill: (index: number) => number) => (array: Uint8Array) => array.map((_, index) => fill(index));

    expect(newAssetId(bytes((index) => index * 17))).toBe("00112233445566778899aabbccddeeff");
    expect(newAssetId(bytes(() => 255))).toBe("f".repeat(32));
    expect(newAssetId()).toMatch(/^[0-9a-f]{32}$/);
    expect(newAssetId()).not.toBe(newAssetId());
  });
});

describe("formatSize", () => {
  test("names bytes, kilobytes and megabytes", () => {
    expect(formatSize(900)).toBe("900 B");
    expect(formatSize(12_300)).toBe("12 KB");
    expect(formatSize(1_572_864)).toBe("1.5 MB");
  });
});

describe("attachmentRecords", () => {
  test("uploads each file with its type and keeps the id, never the url", async () => {
    const port = fakePort();
    const onUploaded: number[] = [];

    const records = await uploadAttachments(port, [pendingOf("shot.png", 100), pendingOf("rows.csv", 50)], (index) => onUploaded.push(index));

    expect(port.puts.map(([meta, length]) => [meta.name, meta.contentType, length])).toEqual([
      ["shot.png", "image/png", 100],
      ["rows.csv", "text/csv", 50],
    ]);
    expect(records).toEqual([
      { id: port.puts[0]?.[0].id, name: "shot.png", contentType: "image/png", sizeBytes: 100 },
      { id: port.puts[1]?.[0].id, name: "rows.csv", contentType: "text/csv", sizeBytes: 50 },
    ]);
    expect(onUploaded).toEqual([0, 1]);
    expect(records.every((record) => Object.keys(record).toSorted().join() === "contentType,id,name,sizeBytes")).toBe(true);
  });

  test("deletes the files it uploaded when a later upload fails", async () => {
    const tried: AssetMeta[] = [];
    const port = fakePort({
      put: async (meta, bytes): Promise<Attachment> => {
        tried.push(meta);
        if (tried.length === 2) {
          throw { code: "too_large", message: "over the per-file limit" };
        }
        return { ...meta, sizeBytes: bytes.length };
      },
    });
    const pending = ["a.png", "b.png", "c.png"].map((name) => pendingOf(name, 1));

    await expect(uploadAttachments(port, pending)).rejects.toThrow("over the per-file limit");

    // The first file, the one that went up, is the one deleted; the third was never tried.
    expect(port.removed).toEqual([tried[0]?.id]);
    expect(tried.map((meta) => meta.name)).toEqual(["a.png", "b.png"]);
  });

  test("rejects with the reason of a failed upload", async () => {
    const port = fakePort({
      put: async () => {
        throw { code: "too_large", message: "over the per-file limit" };
      },
    });

    await expect(uploadAttachments(port, [pendingOf("a.png", 1)])).rejects.toSatisfy((error: Error) => error.message === "over the per-file limit");
  });
});

describe("safeName", () => {
  test("keeps a plain name and replaces what a prompt or a path could misread", () => {
    expect(safeName("export-mock v2.png")).toBe("export-mock v2.png");
    expect(safeName("a'$(touch x)'.png")).toBe("a_touch x_.png");
    expect(safeName("../../etc/passwd")).toBe("_.._etc_passwd");
    expect(safeName("")).toBe("file");
  });
});

describe("uploadAttachments", () => {
  test("stores the raw name in the asset and the safe name in the record", async () => {
    const port = fakePort();

    const [record] = await uploadAttachments(port, [pendingOf("résumé's v2.pdf", 4)]);

    expect(port.puts[0]?.[0].name).toBe("résumé's v2.pdf");
    expect(record?.name).toBe("r_sum_s v2.pdf");
  });

  test("gives each file an asset id of 32 lowercase hex characters", async () => {
    const port = fakePort();

    await uploadAttachments(port, [pendingOf("a.png", 1), pendingOf("b.png", 1)]);

    const ids = port.puts.map(([meta]) => meta.id);
    expect(ids.every((id) => /^[0-9a-f]{32}$/.test(id))).toBe(true);
    expect(new Set(ids).size).toBe(2);
    expect(newAssetId()).toMatch(/^[0-9a-f]{32}$/);
  });

  test("refuses a file whose type is not accepted before it uploads any", async () => {
    const port = fakePort();

    await expect(uploadAttachments(port, [pendingOf("a.png", 1), pendingOf("tool.zip", 1)])).rejects.toThrow("tool.zip: this type is not accepted");

    expect([port.puts, port.removed]).toEqual([[], []]);
  });
});

describe("pasteAsksTheShell (a picture WebKitGTK leaves out of the paste)", () => {
  const empty = { types: [], files: { length: 0 } };

  test("a paste that carries nothing at all asks the shell for the clipboard's picture", () => {
    expect(pasteAsksTheShell(empty, true)).toBe(true);
  });

  test("a paste with no clipboard data asks the shell too", () => {
    expect(pasteAsksTheShell(null, true)).toBe(true);
  });

  test("a text paste never asks: the text goes into the field at once", () => {
    expect(pasteAsksTheShell({ types: ["text/plain"], files: { length: 0 } }, true)).toBe(false);
  });

  test("a paste that carries a file never asks: the file is taken from the event", () => {
    expect(pasteAsksTheShell({ types: ["Files"], files: { length: 1 } }, true)).toBe(false);
  });

  test("with no shell (a remote tab) a paste never asks", () => {
    expect(pasteAsksTheShell(empty, false)).toBe(false);
  });
});
