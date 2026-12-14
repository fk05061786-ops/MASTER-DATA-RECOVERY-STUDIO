# M7 Validation Report — commit 23814c5 (CI run #22)

Status: **BLOCKED at execution venue** — prepared and CI-verified from the
Termux host; no Windows runtime test below was executed in this session.
Nothing here claims Windows execution inside `proot`.

## Environment of this validation host

- Termux + proot Linux, `aarch64`, kernel
  `6.17.0-PRoot-Distro`. No Windows, no Wine, no QEMU found in PATH.
- Repo HEAD verified: `23814c5` ("M6: engine hardening …"), tree clean,
  `origin` = `github.com/fk05061786-ops/MASTER-DATA-RECOVERY-STUDIO`;
  `git ls-remote origin HEAD` returns the same SHA.
- `gh` present but **not logged in**; no `GH_TOKEN`/`GITHUB_*` env vars;
  `~/.ssh` has no config/keys — no reachable Windows machine/VM.

## CI evidence (read via GitHub API, unauthenticated; repo is public)

| Item | Value |
|---|---|
| Run | #22, id `49262216220`, head `23814c5`, `completed` / `success`, 2026-12-14T10:11:10Z |
| Jobs | `linux` success, `ui` success, `windows` success |
| Windows job steps (all success) | `cargo test --workspace`; `cargo build --workspace --target x86_64-pc-windows-msvc`; `cargo build --release -p mdrs-cli …`; UI build (`npm ci && npm run build`); `cargo check --manifest-path src-tauri/Cargo.toml --target x86_64-pc-windows-msvc`; **`cargo test --manifest-path src-tauri/Cargo.toml …` (mdrs-tauri unit tests execute on the Windows runner)**; debug build; `tauri build` release bundle; both artifact uploads |
| Prior run note | Run #19 (`ca2bc4d`) failed — the original `save_session_unknown_filesystem_refused` Windows panic, fixed in `ba78377` |

This proves compile, link, and unit-test execution on a GitHub-hosted
`windows-latest` runner. It does **not** prove GUI behavior, device access,
or anything requiring physical media (see `docs/WINDOWS-CI-ARTIFACT.md`).

## Artifact download: BLOCKED (auth)

| Artifact | Id | Size (bytes) | Expired | Bytes obtained |
|---|---|---|---|---|
| `mdrs-tauri-windows-x64` | `16739431014` | 7,299,472 | no | **No — HTTP 401** |
| `mdrs-cli-windows-x64` | `16739316144` | 206,996 | no | **No — HTTP 401** |

Artifact zip download via the GitHub API requires authentication even for
public repos; this host has no GitHub credentials. **No SHA-256 was recorded
because the bytes were never obtained.** On the Windows machine, after
downloading from the run page (run #22 → Artifacts), record:

```powershell
Get-FileHash .\mdrs-tauri-windows-x64.zip -Algorithm SHA256
Get-FileHash .\mdrs-cli-windows-x64.zip -Algorithm SHA256
# after unzip:
Get-FileHash .\mdrs-tauri.exe -Algorithm SHA256
Get-FileHash .\mdrs-cli.exe -Algorithm SHA256
```

Retention is 14 days from 2026-12-14 — re-run CI if expired.

## Runtime test results

| # | Test | Result | Evidence |
|---|---|---|---|
| 1 | Download artifacts + SHA-256 | **BLOCKED** | Metadata verified; download 401 (no auth) |
| 2 | Read-only source handling; destination/session collision refusal on Windows | **NOT EXECUTED** | No Windows venue. (Logic unit-tested on Linux in M5/M6.) |
| 3a | `list_devices` | **NOT EXECUTED** on Windows GUI/hardware | Unit tests only |
| 3b | `scan` (device + image) | **NOT EXECUTED** on Windows hardware | Unit + CI-runner tests only |
| 3c | `recover` (+ optional report) | **NOT EXECUTED** on Windows hardware | Unit tests only |
| 3d | `create_image` | **NOT EXECUTED** on Windows hardware | Unit tests only |
| 3e | `carve` + `extract_carve` | **NOT EXECUTED** on Windows hardware | Unit tests only |
| 3f | `save_session` / `load_session` / `recover_from_session` | **NOT EXECUTED** on Windows hardware | Unit tests passed on Linux **and** on the windows-latest CI runner (step above) |
| 4a | M6 `u64` cluster values | **NOT EXECUTED** on physical Windows | Engine tests passed on Linux + windows-latest runner |
| 4b | Bounded LZNT1 recovery (compressed `$DATA`) | **NOT EXECUTED** on physical Windows | Synthetic-fixture tests on Linux + windows-latest runner |
| 4c | Encrypted/invalid NTFS refusal | **NOT EXECUTED** on physical Windows | Parse-refusal tests on Linux + windows-latest runner |

No pass is claimed for any row marked NOT EXECUTED / BLOCKED.

## Operator runbook (real Windows machine)

Follow `docs/WINDOWS-CI-ARTIFACT.md` and `docs/UI-ENGINE-BRIDGE.md` §5.
Safety rules are non-negotiable: sources read-only; destinations never on
the source image/device/volume; session refused when `verify_source`
fails; encrypted NTFS refused; unsigned bundle (expect SmartScreen).

1. Download `mdrs-tauri-windows-x64` from run #22; record SHA-256 (above).
   Unzip; run `mdrs-tauri.exe` (portable) or the bundle installer.
2. Prepare sacrificial test media (never production data): a USB stick or
   image with FAT32, exFAT, and NTFS filesystems, each containing known
   live + deleted files with recorded SHA-256 of contents. On NTFS also:
   a named stream (`fsutil file setinformationsize` / `Set-Content -Stream`),
   a file large enough to span extension records if feasible, a
   >4 GiB file on exFAT/NTFS if space allows,
   **compressed file**: `compact /c <file>` then confirm
   `compact /q` shows LZNT1-compressed,
   **encrypted file**: `cipher /e <file>` (EFS) — must be refused.
3. In the UI: `list_devices` lists the USB (`PhysicalDriveN` may need
   elevation for fixed disks; removable usually works unprivileged).
4. `scan` device + image: entries match known files; deleted =
   BestEffortGuess; NTFS named stream listed as `path:stream`.
5. Collisions (each must be refused before any write):
   output = source image path; output inside source device path;
   session path = source; report path = output path.
6. `recover` a live and a deleted file to a **different** physical disk;
   verify size + SHA-256; deleted output labeled unverified. Repeat with
   a report file; check report entry (path/size/SHA-256/label).
7. `recover` the LZNT1-compressed file (CLI: `mdrs-cli.exe recover …`
   and/or UI session flow); verify SHA-256 against the original content.
   Recover the EFS-encrypted file: must be refused (not listed/recovered).
8. `create_image` the USB to `.img`+map on another disk; verify size and
   good-range SHA-256; cancel mid-image once (map must remain resumable).
9. `carve` + `extract_carve` on the image; outputs unverified by design.
10. Sessions: `save_session`, then `load_session` against the same source
    (verified) and against a **different** image (must refuse:
    "session refused"); `recover_from_session` one entry; verify bytes.
11. Cancel a long scan/image from the UI; confirm prompt stop and
    partial-output handling (§5 criteria).
12. Record: Windows edition/build, WebView2 presence, elevation used,
    media types/sizes, per-step pass/fail, any SmartScreen/AV warnings.

## Bugs / regressions found in M7 prep

None. Prep found only the two execution blockers above (401 auth; no
Windows venue). No code was changed for M7 in this session.

## Unverified remainder

Everything in the runtime table marked NOT EXECUTED: all GUI flows,
physical-device discovery/open (incl. non-admin `PhysicalDriveN`),
read-only enforcement on real media, installer launch, progress/cancel
timing on hardware, named-stream and extension-record recovery on real
NTFS volumes, >4 GiB file handling, LZNT1 recovery of a genuine
Windows-compressed file, and EFS refusal on a real encrypted file.
CI-runner test passes (Linux + windows-latest) cover none of these
hardware paths.
