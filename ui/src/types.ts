/**
 * Data the UI renders. Everything here is layout-only for M5 Step 1:
 * no engine connection exists yet, so device data defaults to empty.
 */

export interface DeviceInfo {
  /** Stable engine/discovery id (e.g. from `mdrs-cli list`). */
  id: string;
  /** Human-readable device name/model. */
  name: string;
  /** Total size in bytes. */
  sizeBytes: number;
  /** Detected filesystem label, e.g. "NTFS", "exFAT", "FAT32", "unknown". */
  filesystem: string;
}

/**
 * Clearly-labelled sample rows for layout testing ONLY.
 * Never presented as real devices; the toggle defaults to off.
 */
export const SAMPLE_DEVICES: DeviceInfo[] = [
  { id: "sample-0", name: "Sample Disk 0 (not real)", sizeBytes: 512_110_190_592, filesystem: "NTFS" },
  { id: "sample-1", name: "Sample USB 1 (not real)", sizeBytes: 62_914_560_000, filesystem: "exFAT" },
];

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
