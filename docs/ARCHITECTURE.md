# Architecture

MDrs (Master Data Recovery Studio) is a read-only data-recovery studio built as
three Rust crates, a Tauri 2 desktop shell, and a React UI. The source device or
image is **never written to**; every write goes to a new, separate destination
file that the backend proves cannot collide with the source.

## Components and data flow

```mermaid
flowchart TD
    subgraph UI["React UI (ui/src)"]
        Screens["Screens: Dashboard, Drives, Scan, Results, Image, Carve, Help, Settings"]
        Picker["SourcePicker (device / image-file)"]
        PreviewUI["PreviewModal (256 KiB bounded)"]
        Screens --> Picker
        Screens --> PreviewUI
    end

    subgraph Shell["Tauri shell (src-tauri/src/lib.rs)"]
        Cmds["Commands: list_devices, scan, recover, preview_entry,<br/>preview_bytes, create_image, carve, extract_carve,<br/>session_info, save_session, load_session, recover_from_session, cancel"]
        Guard["sanitize() + exactly-one-source validation<br/>output_dest() / ensure_no_conflict() / ensure_free_space()"]
        Cmds --> Guard
    end

    subgraph Engine["mdrs-engine (crates/engine)"]
        Scan["FAT32 / exFAT / NTFS scan"]
        Rec["Live + deleted recovery (LZNT1 bounded,<br/>encrypted NTFS refused)"]
        Carve["Signature carving (PNG/JPEG/PDF)"]
        Img["Imaging with bad-sector map (resumable)"]
        Sess["Sessions + verify_source + reports"]
    end

    subgraph Ports["mdrs-ports (crates/ports)"]
        Dev["ReadOnlyDevice trait: size() + read_at() only<br/>FileDevice (read-only open) / MemoryDevice (tests)"]
        Disc["discovery: windows (CreateFileW + IOCTL,<br/>zero-access listing fallback) / linux (sysfs)"]
        Space["space: available_space_bytes<br/>(GetDiskFreeSpaceExW / statvfs)"]
    end

    OS["Operating system: physical drives / USB (read-only IOCTL)<br/>or .img/.dd/.raw image files (read-only open)"]

    UI -->|"Tauri IPC (JSON requests)"| Cmds
    Guard --> Scan
    Guard --> Rec
    Guard --> Carve
    Guard --> Img
    Guard --> Sess
    Scan --> Dev
    Rec --> Dev
    Carve --> Dev
    Img --> Dev
    Dev --> OS
    Disc --> OS
    Space --> OS
```

## Trust boundaries

1. **UI → shell (untrusted input).** Every string arriving over Tauri IPC
   (paths, device ids, entry paths) is truncated/validated by `sanitize()` in
   `src-tauri/src/lib.rs`. Exactly one source must be present
   (`deviceId` XOR `imagePath`). Output destinations are canonicalized
   (`output_dest()` — the parent folder must already exist) and checked with
   `ensure_no_conflict()` so an output can never be, or live under, the source.
2. **Shell → engine.** The engine (`crates/engine`) is pure read-only logic over
   a `ReadOnlyDevice`. It parses on-disk structures, decompresses LZNT1 within
   strict bounds, refuses encrypted NTFS data, and recovers entries into a
   caller-supplied writer. It has no path or destination knowledge.
3. **Engine → ports.** `mdrs-ports` exposes exactly two operations on a source:
   `size()` and `read_at()`. There is deliberately **no write method** on any
   device type. `FileDevice` opens sources read-only (`read(true)`).
4. **Ports → OS.** Windows discovery uses `CreateFileW` + read-only IOCTLs and
   never `GENERIC_WRITE`; when raw-drive access is denied (non-elevated user)
   it falls back to a zero-access query-only handle so drives still *list*
   (scanning a physical drive still requires elevation; image files never do).

## Safety invariants

- Sources are opened read-only everywhere; no code path writes to a source.
- Recovered files, images and maps are created with `create_new` and refused on
  collision with the source or among themselves; failed/partial outputs are
  removed (handle dropped first) so a retry is never blocked by a leftover.
  Reports are appended atomically; sessions save atomically (a prior session
  file at the same path is replaced) — still never onto the source.
- **Free-space precheck:** `recover`, `recover_from_session`, `extract_carve`
  and `create_image` refuse before writing when the destination volume's
  available space is provably less than the bytes to write
  (`mdrs_ports::space::available_space_bytes`). If free space cannot be
  determined, the check does not block.
- **Bounded preview:** `preview_entry` recovers an entry in memory through the
  same engine path as a real recovery (so encrypted entries are refused),
  capped at 256 KiB with no temporary files on disk. `preview_bytes` reads a
  bounded range for carved hits. Carved/deleted previews are labelled
  `UNVERIFIED` in the UI.
- Sessions are trusted only after `verify_source` matches the selected source
  (size + first-1 MiB hash); a mismatch is refused.
- Deleted and carved results are unverified guesses; recovery is never
  guaranteed (TRIM, overwrite, encryption and damage can make data
  unrecoverable — see the in-app Help screen).
