/**
 * Wire types mirroring the Rust structs in `src-tauri/src/lib.rs`
 * (serde camelCase). Keep in sync with the backend: fields the backend
 * does not send (e.g. a per-device filesystem, encrypted/compressed
 * flags on scan entries) are deliberately absent — the UI must not
 * invent them.
 */

/** Keep in step with `ui/package.json`, `src-tauri/Cargo.toml`, `tauri.conf.json`. */
export const APP_VERSION = "0.1.0";

export interface DeviceInfo {
  id: string;
  name: string;
  sizeBytes: number | null;
  /** "disk" | "partition" (backend `kind`). */
  kind: string;
  parentId: string | null;
  removable: boolean | null;
}

export interface ScanEntryInfo {
  path: string;
  sizeBytes: number;
  firstCluster: number;
  deleted: boolean;
  /** "Live" | "BestEffortGuess" | "Carved". */
  confidence: string;
}

export interface ScanResultInfo {
  filesystem: string;
  entries: ScanEntryInfo[];
}

export interface RecoverResultInfo {
  filesystem: string;
  confidence: string;
  bytesWritten: number;
  outputName: string;
}

export interface ProgressEvent {
  operationId: string;
  stage: string;
  done: number;
  total: number;
  badBytes: number;
}

export interface BadRangeInfo {
  offset: number;
  length: number;
}

export interface ImageResultInfo {
  totalBytes: number;
  goodBytes: number;
  badBytes: number;
  badRanges: BadRangeInfo[];
  resumedFrom: number;
  verdict: string;
  outputName: string;
  mapName: string;
}

export interface CarveHitInfo {
  offset: number;
  size: number;
  /** "png" | "jpeg" | "pdf". */
  kind: string;
}

export interface CarveResultInfo {
  hits: CarveHitInfo[];
}

export interface ExtractCarveResultInfo {
  offset: number;
  size: number;
  kind: string;
  bytesWritten: number;
  outputName: string;
}

export interface SessionInfoResult {
  filesystem: string;
  sourceSize: number;
  entryCount: number;
  live: number;
  bestEffort: number;
  carved: number;
  deleted: number;
}

export interface SaveSessionResult {
  filesystem: string;
  entryCount: number;
  sourceSize: number;
  sessionName: string;
}

export interface LoadSessionResult extends SessionInfoResult {
  verified: boolean;
}

export interface RecoverFromSessionResult {
  filesystem: string;
  confidence: string;
  bytesWritten: number;
  outputName: string;
}

/** Which source a screen operates on: exactly one is sent to the backend. */
export type SourceKind = "device" | "image";

export interface SourceSelection {
  kind: SourceKind;
  deviceId: string;
  imagePath: string;
}

/** Backend request source fields: exactly one of deviceId/imagePath set. */
export function selectionFields(sel: SourceSelection): {
  deviceId: string | null;
  imagePath: string | null;
} {
  return sel.kind === "device"
    ? { deviceId: sel.deviceId || null, imagePath: null }
    : { deviceId: null, imagePath: sel.imagePath.trim() || null };
}

/** Bounded read-only preview payload (first 256 KiB; no temp files). */
export interface PreviewResultInfo {
  kind: string;
  mime: string;
  dataBase64: string;
  text: string | null;
  sizeBytes: number;
  truncated: boolean;
  confidence: string;
  filesystem: string;
}

export function formatBytes(n: number): string {
  if (n === 0) return "0 B";
  const units = ["B", "KiB", "MiB", "GiB", "TiB"] as const;
  let v = n;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i += 1;
  }
  const shown = i === 0 ? String(Math.round(v)) : v.toFixed(1);
  return `${shown} ${units[i]}`;
}
