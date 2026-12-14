/** Client-side path helpers for building destination paths. The backend
 * re-validates every destination (parent must exist, create_new,
 * source-collision refusal) — these helpers only construct the string. */

export function joinPath(folder: string, name: string): string {
  const f = folder.trim();
  if (!f) return name;
  const sep = f.includes("\\") ? "\\" : "/";
  return f.endsWith("\\") || f.endsWith("/") ? `${f}${name}` : `${f}${sep}${name}`;
}

/** Last path segment of an engine entry path ("DOCS/CHILD.TXT" -> "CHILD.TXT"). */
export function entryName(path: string): string {
  const parts = path.split(/[\\/]/).filter((p) => p.length > 0);
  return parts.length > 0 ? parts[parts.length - 1] : path;
}

const WINDOWS_RESERVED = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?$/i;

/** Make a scan-entry name safe to use as an output file name on Windows.
 * NTFS named streams arrive as "file.txt:stream" — ':' becomes '_'. */
export function sanitizeFileName(name: string): string {
  let out = name.replace(/[\\/:*?"<>|\u0000-\u001f]/g, "_").trim();
  out = out.replace(/\.+$/, "").trim();
  if (!out) out = "recovered-file";
  if (WINDOWS_RESERVED.test(out)) out = `_${out}`;
  return out;
}

/** Insert " (2)", " (3)", … before the extension when a name is taken. */
export function dedupeName(name: string, taken: Set<string>): string {
  if (!taken.has(name)) {
    taken.add(name);
    return name;
  }
  const stem = name.lastIndexOf(".");
  let n = 2;
  let candidate = name;
  while (taken.has(candidate)) {
    candidate =
      stem > 0 ? `${name.slice(0, stem)} (${n})${name.slice(stem)}` : `${name} (${n})`;
    n += 1;
  }
  taken.add(candidate);
  return candidate;
}

export function carveExtension(kind: string): string {
  switch (kind) {
    case "png":
      return "png";
    case "jpeg":
      return "jpg";
    case "pdf":
      return "pdf";
    default:
      return "bin";
  }
}
