# UI–Engine Bridge Design (Tauri 2)

This document describes the design for connecting the React/Vite UI (`ui/`) to the Rust engine via Tauri 2 commands. It covers command surface, safety rules, untrusted-data handling, and verification requirements for a real Windows machine.

---

## 1. Command Surface

All commands are exposed from the Rust side (Tauri backend) and invoked from the UI via `invoke` / `invokeTauriCommand`. The UI never calls the CLI binary directly.

| Command | Input | Output / Events | Notes |
|---------|-------|-----------------|-------|
| `list_devices` | `{}` | `Device[]` | Read-only discovery. Windows uses IOCTLs; Linux uses sysfs/proc. |
| `scan` | `ScanParams` | `ScanResult` + `progress` events | Long-running; supports cancellation. |
| `recover` | `RecoverParams` | `RecoverResult` + `progress` events | Long-running; supports cancellation. |
| `image` | `ImageParams` | `ImageResult` + `progress` events | Long-running; supports cancellation; produces bad-sector map. |
| `cancel` | `{ operation_id: string }` | `{}` | Cooperative cancellation via `CancelToken`. |
| `progress` (event) | — | `ProgressEvent` | Streamed from backend to UI for all long ops. |

### 1.1 Shared Types (TypeScript ↔ Rust via `ts-rs` or manual sync)

```ts
// Device (from ports::StorageDevice)
interface Device {
  id: string;                 // stable opaque id for --device
  name: string;               // e.g. "PhysicalDrive0", "/dev/sda"
  size_bytes: number;         // u64 from Rust (sent as number, JS safe up to 2^53)
  kind: "disk" | "partition" | "unknown";
  filesystem?: "fat32" | "exfat" | "ntfs" | "unknown";
  removable: boolean;
}

// ScanParams
interface ScanParams {
  source: { type: "image"; path: string } | { type: "device"; id: string };
  save_session?: string;      // optional path to save session file
}

// ScanResult (subset of engine::ScanResult)
interface ScanResult {
  filesystem: "fat32" | "exfat" | "ntfs" | "unknown";
  entries: ScanEntry[];       // capped at 100_000
  truncated: boolean;         // true if cap hit
  session_path?: string;      // if save_session was provided
}

// ScanEntry
interface ScanEntry {
  path: string;               // sanitized, no "..", no control chars
  name: string;               // sanitized
  size: number;               // u64 (JS number)
  deleted: boolean;
  confidence: "Live" | "BestEffortGuess" | "CarvedUnverified";
  stream?: string;            // present for named $DATA streams (NTFS)
  first_cluster?: number;     // u32 (NTFS) — may be truncated for LCN ≥ 2^32
}

// RecoverParams
interface RecoverParams {
  source: { type: "image"; path: string } | { type: "device"; id: string };
  entry_path: string;         // path from ScanEntry (or "path:stream" for NTFS)
  output_path: string;        // MUST not exist; parent must exist
  load_session?: string;      // optional session file
  report_path?: string;       // optional recovery report output
}

// RecoverResult
interface RecoverResult {
  bytes_written: number;      // u64
  sha256: string;             // hex, of output file
  confidence: "Live" | "BestEffortGuess" | "CarvedUnverified";
  report_path?: string;
}

// ImageParams
interface ImageParams {
  source: { type: "image"; path: string } | { type: "device"; id: string };
  output_path: string;        // MUST not exist; parent must exist
  map_path?: string;          // optional bad-sector map file
}

// ImageResult
interface ImageResult {
  total_bytes: number;
  bad_sector_count: number;
  bad_ranges: { offset: number; length: number }[];
  sha256_good_ranges: string; // hex, of all good ranges concatenated
  verdict: "COMPLETE" | "INCOMPLETE";
  map_path?: string;
}

// ProgressEvent (streamed)
interface ProgressEvent {
  operation_id: string;       // correlates with the command that started it
  phase: "scan" | "recover" | "image" | "carve";
  current: number;            // bytes or items processed
  total: number;              // total bytes or items (may be 0 if unknown)
  message?: string;           // human-readable status
}
```

---

## 2. Safety Rules (Enforced in Rust Backend)

The UI is **untrusted**. All safety invariants are enforced in the Rust command handlers, never delegated to the UI.

| Rule | Enforcement Location | Rationale |
|------|---------------------|-----------|
| **Read-only source open** | `ports::open_selection` / `open_target` | Source devices/images opened with read-only flags (Windows `FILE_READ_DATA`, Linux `O_RDONLY`). |
| **Output `create_new`** | `std::fs::OpenOptions::create_new(true)` | Destination file must not exist; prevents accidental overwrite. |
| **Path sanitization** | `sanitize_path` in engine | Strip `..`, control chars, null bytes; reject absolute paths for output. |
| **Output outside source** | `is_output_under_source` check | Reject if output path resolves inside the source image/device mount. |
| **Device parent-disk conflict** | `resolve_device_id` → parent disk path check | `recover --device` refuses if output is on the same physical disk. |
| **Size guards** | `hostile_size_guard` in recover | Reject if claimed size > source capacity or > `MAX_RECOVER_SIZE` (configurable, default 1 TiB). |
| **Cancellation cleans partial output** | `CancelToken` + `Drop` impl | On `Cancelled`, delete any partially written output file. |
| **No panics on corrupt input** | Fuzz-driven parser caps (entry/record/run caps) | All parsers bounded; corrupt input yields errors, never panics. |

---

## 3. Untrusted-Data Handling in the UI

The UI receives data from the engine (scan results, progress, device list) and must treat it as **untrusted until validated**.

| Data | Risk | Mitigation in UI |
|------|------|------------------|
| `ScanEntry.path` / `name` | Path traversal, control chars, Unicode tricks | Sanitize for display only (escape HTML, limit length); never pass back to engine without re-validation. |
| `size` (u64) | Integer overflow in JS ( > 2^53 ) | Store as `bigint` or string; validate ≤ `Number.MAX_SAFE_INTEGER` before arithmetic. |
| `sha256` | Injection if interpolated | Treat as opaque hex string; never `eval` or `innerHTML`. |
| `progress.current/total` | Division by zero, negative | Guard `total > 0` before computing percentage. |
| `Device.id` | Command injection if passed to shell | Never interpolate into shell; always use `invoke` with structured args. |
| `report_path` / `map_path` | Directory traversal | Validate in Rust backend; UI only displays, never constructs. |

**UI-side validation helpers** (in `ui/src/types.ts` or a new `validation.ts`):

```ts
export function sanitizeForDisplay(s: string, maxLen = 256): string {
  return s.slice(0, maxLen).replace(/[^\x20-\x7E]/g, "�");
}
export function safeSize(n: number | bigint): bigint {
  const v = typeof n === "bigint" ? n : BigInt(Math.floor(n));
  if (v < 0n) throw new Error("negative size");
  return v;
}
export function isSafeOutputPath(userPath: string): boolean {
  // Basic client-side guard; real enforcement is in Rust
  return !path.isAbsolute(userPath) && !userPath.includes("..");
}
```

---

## 4. Tauri 2 Integration Notes

| Aspect | Decision |
|--------|----------|
| **Command registration** | `#[tauri::command]` on async fns in `src-tauri/src/commands.rs`; `invoke` from UI. |
| **State** | `tauri::State<'_, EngineState>` where `EngineState` holds `Arc<Mutex<CancelTokenRegistry>>` and any shared config. |
| **Progress streaming** | `tauri::Emitter` + `window.emit("progress", event)` from background tasks spawned via `tauri::async_runtime::spawn`. |
| **Cancellation** | `CancelToken` stored in registry keyed by `operation_id` (UUID); `cancel` command looks up and trips the token. |
| **File dialogs** | Tauri `dialog` plugin for picking source image / output file / session file / map file. |
| **Sidecar** | `mdrs-cli` can be bundled as a sidecar for headless use, but UI uses in-process commands. |
| **Build** | `cargo tauri build` produces `.msi` / `.exe` installer; `ui/` built via `vite build` into `src-tauri/../ui/dist`. |
| **Permissions** | `tauri.conf.json` `capabilities` allow only the listed commands + `dialog` + `fs` (restricted to user-selected paths). |

---

## 5. Verification Requirements (Real Windows Machine)

The following **must be verified on a physical Windows machine** (not cross-compile, not VM without USB passthrough):

| Test | Method | Pass Criteria |
|------|--------|---------------|
| **Device discovery** | `list_devices` on Windows 10/11 | Lists physical disks (`PhysicalDriveN`) and partitions with correct size, removable flag. |
| **Read-only open** | `scan --device <id>` on a USB stick / SD card | Opens without write access; `scan` completes; no handle leaks (verify with Process Explorer). |
| **`scan --device` NTFS** | NTFS-formatted USB with live + deleted files | Returns entries matching known files; deleted marked `BestEffortGuess`. |
| **`recover --device`** | Recover a deleted file to a different physical disk | Output file created with `create_new`; size + SHA-256 match source data; deleted output labeled unverified. |
| **`image --device`** | Image a USB stick to `.img` + map | Output size = source size; SHA-256 of good ranges matches; bad-sector map records any unreadable sectors. |
| **Cancellation** | Ctrl-C / UI cancel during long `image` / `scan` | Operation stops within ~100 ms; partial output deleted (recover) or map resumable (image); UI shows "cancelled". |
| **Progress events** | UI subscribes to `progress` during `scan` / `image` | Events arrive at least every 500 ms; `current ≤ total`; no UI freeze. |
| **Named stream recover** | NTFS with `$DATA:stream` | `recover` with `path:stream` extracts only that stream; unknown stream refused. |
| **Extension record recover** | NTFS with fragmented MFT (extension records) | `scan` lists files from extension records; `recover` extracts data correctly. |
| **Carve on device** | `carve --device <id>` | Lists PNG/JPEG/PDF hits; extracts by offset; output unverified. |
| **Session save/load** | `scan --save-session` → `recover --load-session` | Session loads without rescan; recover uses session entries. |
| **Recovery report** | `recover --report <file>` | Report written with per-file: path, size, SHA-256, confidence, error. |
| **Large file (>4 GiB)** | exFAT/NTFS file > 4 GiB | `scan` reports u64 size; `recover` writes full file; SHA-256 matches. |
| **Installer** | Run `.msi` / `.exe` from `cargo tauri build` | Installs to `Program Files`; starts; UI lists devices; no antivirus false positive (submit to VT if needed). |
| **Non-admin device access** | Run as standard user | `list_devices` works; `scan --device` on removable media works; `PhysicalDriveN` may require admin (documented). |

---

## 6. Open Questions / Future Work

- **Sidecar vs in-process**: Current design uses in-process commands. If CLI parity is needed, bundle `mdrs-cli` as a sidecar and expose a `run_cli` command (with strict arg validation).
- **Auto-updates**: Tauri updater plugin; requires code signing cert and update server.
- **Telemetry / crash reporting**: Opt-in only; no PII; respect `DoNotTrack`.
- **Linux/macOS parity**: Same commands work; device discovery uses `sysfs`/`IOKit`; test on each platform.

---

## 7. Minimal Implementation Checklist

- [ ] `src-tauri/` scaffold (`cargo tauri init` in repo root or `ui/`)
- [ ] `commands.rs` with the 6 commands + progress emitter
- [ ] `types.rs` mirroring the TS interfaces (use `ts-rs` for codegen)
- [ ] `tauri.conf.json` capabilities allowlist
- [ ] UI: `useTauriCommands` hook wrapping `invoke` + `listen("progress")`
- [ ] UI: file dialogs for source/output/session/map paths
- [ ] UI: progress UI (spinner + bar + cancel button)
- [ ] CI: add `tauri` build job (Linux + Windows) — separate PR