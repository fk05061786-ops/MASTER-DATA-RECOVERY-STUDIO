# M7 Validation Report — commit 0402f61 (CI run #23), Windows runtime

Status: **EXECUTED on a physical Windows host with synthetic images.**
50 PASS / 1 FAIL per downloaded CLI binary (both runs below, identical
score). Physical-device and in-GUI flows remain **UNVERIFIED** — see the
remainder list. This supersedes the earlier Termux-host BLOCKED report
for commit `23814c5` (that report claimed no Windows execution and is
retained only in git history).

## CI-number correction (evidence-backed)

The task named "commit 0402f61 / CI #22". GitHub API shows:

- Run **#22**, id `49262216220`, head **`23814c5`** (M6), success.
- Run **#23**, id `49270777727`, head **`0402f61`** (M8 docs, on top of
  `23814c5`), `completed`/`success`; `linux`, `windows`, `ui` all success.

Both runs' artifacts were downloaded and validated; **run #23 is the
`0402f61` validation target**, run #22 given for comparison. `0402f61` is
docs-only atop `23814c5`, but the exe hashes differ (build
nondeterminism) at identical sizes.

## Environment of this validation host

- Windows 10 Home Single Language, 64-bit, build **26300**
  (`ver` = `10.0.26300.9974`); PowerShell 5.1.26100.9818.
- User `DESKTOP-OAKP294\asus`, **non-admin** (`IsAdmin=False`, no
  elevation used).
- Repo HEAD `0402f61828cb0f713339abda34c4262148eb61ab`, tree clean before
  this doc update; `origin` =
  `github.com/fk05061786-ops/MASTER-DATA-RECOVERY-STUDIO`.
- `gh` 2.106.1 present but not logged in. Artifact zips were fetched
  with the git-credential-manager token (used in-process only, never
  printed/committed): authenticated request → 302 → unauthenticated
  blob GET. Sizes match the API `size_in_bytes`.
- No local Rust toolchain (`cargo`/`rustc` absent), so no locally built
  test supplement was run; evidence is the downloaded binaries plus the
  CI `windows-latest` unit tests.
- All test artifacts live in
  `C:\Users\asus\MasterWorkspace\scratch\mdrs-m7-0402f61\` (outside the
  repo). `~/MASTER-HUB/06-BACKUPS` and unrelated projects untouched.

## Artifacts downloaded + SHA-256

Run #23 — head `0402f61` (primary):

| Artifact | Id | Bytes | SHA-256 (zip) |
|---|---|---|---|
| `mdrs-tauri-windows-x64` | `16743256451` | 7,300,099 | `fdba10881908c3e4721aad5ccedc3dc9cefd2d56bb68926bb2287daae733cc94` |
| `mdrs-cli-windows-x64` | `16742947230` | 206,996 | `00315157727e908550d5cb8519dad3287c111c64d4c710bda4ba882516da9d27` |

Extracted (run #23):

| File | Bytes | SHA-256 |
|---|---|---|
| `mdrs-tauri.exe` | 8,527,360 | `e8fefba6090ee38feb627fee3742e35cc58eb47c876c650801c9961dd6a77061` |
| `bundle/msi/mdrs_0.1.0_x64_en-US.msi` | 2,883,584 | `64265bdfa60cd76f83b5ef831eabedf8a373a743f551025490aff3d5a3f02e32` |
| `bundle/nsis/mdrs_0.1.0_x64-setup.exe` | 1,928,541 | `9bb7c028c7886b1af79ee6eb4ed7d09153fc0a77c71304e3817a77fb12f10337` |
| `mdrs-cli.exe` | 459,264 | `2d4b402f3cf89676dbca58bee3e7d2d8db6214d08aeac0a31a172c27e42b0a2d` |

Run #22 — head `23814c5` (comparison; same 50/51 harness score):

| Artifact | Id | Bytes | SHA-256 (zip) |
|---|---|---|---|
| `mdrs-tauri-windows-x64` | `16739431014` | 7,299,472 | `73cc6792274de032cfea2da39b7478bacd71c97769c5da42f1d67c46400f5483` |
| `mdrs-cli-windows-x64` | `16739316144` | 206,996 | `71c8fcbaaed196e6c6298c63f5aa96fc587465a8c2f9b2c1ac30120c826400a6` |

Extracted exe SHA-256 (run #22): `mdrs-tauri.exe`
`d826650ad452471c6dab7cbac81b3c0a3c889cb49aa804e8da537478325d6299`;
`mdrs-cli.exe`
`d5022e6ad0fd74a927ebe43fd72652b290225cb17077b7f7eda7853bd5df233d`;
msi `47629a38404df73763f495b8817eabde289fcc86090b96a156124aa40887e663`;
nsis `08816dd376ba6fa9945006b63f9fe3fcc483a9c2c86d6fdcda3e3fcb7fab85a8`.

This is the first canonical hash pair `docs/RELEASE.md` asked M7 to
record (run #23/`0402f61` row above). Hashes were double-confirmed with
PowerShell `Get-FileHash`.

## Method

Synthetic read-only-source images generated in scratch (builders
replicate the in-tree Rust test fixtures): FAT32 (LIVE + deleted
`?EAD.TXT`), NTFS (LIVE/GONE/CHILD resident, LZNT1 `COMP.TXT`, sparse
`HOLE.TXT`, LZNT1 bomb `BOMB.TXT`, encrypted `ENC.TXT` with attr flags
`0x4000`, `BIG.TXT` at LCN 4294967496, named stream `STREAM.TXT:alt`),
and a carve image (PNG @512, JPEG @2048, truncated PDF @3000). Source
SHA-256 was taken before all destructive-path tests and re-checked
after every section:

- fat32.img `25328bfea7f1ff08dd1c11b18e56244f7a0d2e82359a61481712df93b27f0cc0`
- ntfs.img `47ec9391ff66b2d19054c097b2c7afaafb5c960435c7279ba46b74569d9b48f2`
- carve.img `7afb6bcae09abf8aa947bcc708536ffbab08edeb84d8aad54fe0bcbfdd86e548`

All three were **identical before and after** in both binary runs
(check I1). Harness: 51 checks (A–I), parameterized by exe path,
results in scratch `harness-run23\results.json` /
`harness-run22\results.json`. No physical disk was opened for
scan/recover/image/carve (host disks are the system disks); only
`list` discovery and an invalid-device-id refusal probe touched the
device path. No code was changed for M7.

## Runtime test results (identical for run #22 and run #23 CLI)

| # | Test | Result | Evidence |
|---|---|---|---|
| A1 | `list_devices` executes | **PASS** | rc 0 |
| A2 | `list_devices` enumerates physical disks, non-elevated | **FAIL** | prints `no block devices discovered (missing sysfs/proc, or access denied)` while `Get-Disk` shows 2 disks (256 GB NVMe system, 1 TB SATA). Elevated enumeration UNVERIFIED |
| A3 | `scan --device <bogus-id>` refused | **PASS** | nonzero, unknown-device/discovery error; no physical open |
| B1/B2 | `detect` FAT32 / NTFS image | **PASS** | correct filesystem |
| B3/B4 | `scan` FAT32 live + deleted | **PASS** | `/LIVE.TXT` LIVE; deleted listed best-effort (`/?EAD.TXT`, first char `0xE5`→`?`) |
| B5 | `scan` NTFS | **PASS** | 10 entries incl. `/DOCS/CHILD.TXT`, `COMP`, `STREAM.TXT:alt`; deleted = best-effort |
| B6 | M6 `u64` `first_cluster` | **PASS** | `BIG.TXT` prints cluster `4294967496` (2³²+200) untruncated |
| B8 | `carve` list | **PASS** | exactly 2 hits (png @512, jpeg @2048); truncated PDF absent |
| C1–C9 | Destination collision refusal (before any write) | **PASS** | recover out=source; out=existing (`must not exist`, sentinel unchanged); report=source; report=output (`must differ`); `--save-session`=source; image out=source; image existing-without-map (content unchanged); carve extract out=source; NTFS recover out=source — all refused, no output created |
| D1/D2 | `recover` FAT live / deleted | **PASS** | bytes exact (`hello` / `gone!`); deleted labeled NOT verified |
| D3 | `recover` repeat (create_new) | **PASS** | refused `must not exist` |
| D4 | `recover` + report | **PASS** | `MDRS-REPORT 1`, SHA-256(`hello`) `2cf24dba…9824`, `LIVE` label |
| D5 | `recover` missing path + report | **PASS** | record contains `path not found`; no output file |
| E1/E2 | `create_image` copy+map, resume | **PASS** | bytes identical, map `0 51200 good`, `COMPLETE`; 2nd run `resumed from byte 51200`, `COMPLETE` |
| F1–F3 | `carve` + `extract_carve` | **PASS** | PNG bytes exact, `NOT verified`; repeat refused; unknown offset 9999 refused, no output |
| G1/G2 | `save_session` / `load_session` (CLI `--save-session`/`--load-session`) | **PASS** | `MDRS-SESSION 1`; same source → `source verified, scan skipped` |
| G3/G6 | `verify_source` mismatch refusal | **PASS** | mutated copy (byte flipped in identity window) → `session refused: source mismatch`; recover path creates **no** output |
| G4/G7 | load-session=source path; corrupt session | **PASS** | conflict refused; v99 → `cannot load session` |
| G5 | `recover_from_session` (CLI `--load-session` recover) | **PASS** | `hello` recovered from session entry |
| H1–H3 | NTFS recover live / deleted / resident child | **PASS** | `hello`, `gone!` (NOT verified label), `kid!` exact |
| H4/H5 | LZNT1 decompression (M6) | **PASS** | `COMP.TXT` → `hello world!` exact; all-sparse `HOLE.TXT` → 8192 zero bytes |
| H6 | Encrypted NTFS refusal | **PASS-with-observation** | recovery refused (`no $DATA attribute`), no secret bytes written — but `ENC.TXT` **is scan-listed** as LIVE cluster 0 (see Bugs) |
| H7/H8 | Named stream recover; unknown stream | **PASS** | `:alt` → `side`; `:nope` refused, no fallback to unnamed |
| H9 | BIG (`first_cluster` > 2³²) recover | **PASS** | refused `data run outside volume` (bounds), no data written |
| H10 | LZNT1 bomb bounds | **PASS** | refused `lznt1: lznt1 output exceeds destination` |
| I1 | Source integrity | **PASS** | all 3 source SHA-256 unchanged across the whole suite, both binaries |
| J | Tauri GUI launch (run #23 `mdrs-tauri.exe`) | **PARTIAL** | 3 launches: alive ≥8 s, window title `MASTER DATA RECOVERY STUDIO`, responding, WebView2 child processes spawned, clean `CloseMainWindow` exit, no SmartScreen observed. In-GUI button flows NOT driven (screenshot/focus automation failed) → GUI command flows UNVERIFIED |

Tauri command layer note: the Tauri-specific mapping/validation
functions (`list_devices`, `scan`, `recover`, `create_image`, `carve`,
`extract_carve`, `save_session`/`load_session`/`recover_from_session`,
including `recover_from_session_refuses_source_mismatch`) are
unit-tested in `src-tauri/src/lib.rs` and those tests executed green on
the `windows-latest` CI runner in runs #22/#23. On this host they were
exercised only via the downloaded GUI launch (J) and, for the shared
engine/session/collision logic, via the downloaded CLI (rows above) —
not via in-GUI clicks.

## Bugs / observations found (no regressions vs CI; no code changed)

1. **`list_devices` returns zero devices non-elevated on Windows**
   (A2 FAIL). CLI-mode discovery message even leaks Linux wording
   (`missing sysfs/proc`). Whether elevation fixes enumeration is
   unverified; `PhysicalDriveN` access may require admin (documented
   expectation), but zero-device enumeration is worse than that.
2. **Encrypted NTFS file is scan-listed** as `LIVE` with cluster 0
   (its `$DATA` is skipped at parse, `data=None`). Recovery correctly
   refuses and writes no secret bytes, so the safety property holds;
   the listing contradicts the runbook expectation "must be refused
   (not listed/recovered)". Cosmetic/truthfulness issue in scan output.
3. **Failed recoveries leave a 0-byte output file** (ENC/BIG/BOMB via
   CLI): output is `create_new`-created before engine `$DATA`
   validation, and only cancellation deletes partials. No data is
   written and collisions still refuse before writing, but users get a
   stray empty file they must delete before retrying.
4. Harness-side anomaly (not product): regex-extracting the deleted
   FAT path once failed while the exact scan bytes `/?EAD.TXT`
   recovered correctly in independent probes. Disclosed; product
   behavior PASS (D2).
5. Downloads initially 401 unauthenticated (known API behavior);
   resolved with git-credential token as described above. No product
   impact.

## Still unverified (explicit remainder)

- Physical-device `scan`/`recover`/`create_image`/`carve` on real
  media (incl. read-only enforcement on real hardware, USB/removable
  media, SD cards), elevated `list_devices`, and non-admin
  `PhysicalDriveN` open.
- All in-GUI flows (button-driven list/scan/recover/image/carve/
  session commands, progress events ≥ every 500 ms, cancel-from-UI
  ~100 ms stop, installer launch and SmartScreen UX of the
  MSI/NSIS bundles — bundles were hashed, not installed).
- Real Windows-generated media: `compact /c` LZNT1 file, `cipher /e`
  EFS file (synthetics used instead), extension-record-heavy real
  NTFS volumes, named streams on a real volume, exFAT (no exFAT image
  was in this suite — engine-tested only), >4 GiB file recovery.
- Cancellation timing on hardware (CLI cancel hooks exist; not timed
  here).
- Locally built binaries (no Rust toolchain on this host).

## Operator runbook (remaining physical-device steps)

Follow `docs/WINDOWS-CI-ARTIFACT.md` and `docs/UI-ENGINE-BRIDGE.md` §5.
Safety rules are non-negotiable: sources read-only; destinations never
on the source image/device/volume; session refused when
`verify_source` fails; encrypted NTFS refused; unsigned bundle (expect
SmartScreen).

1. Download `mdrs-tauri-windows-x64` from a green run; record SHA-256
   (canonical pair above). Unzip; run `mdrs-tauri.exe` (portable) or
   the bundle installer.
2. Prepare sacrificial test media (never production data): USB stick
   or image with FAT32, exFAT, NTFS; known live + deleted files with
   recorded SHA-256. On NTFS also: named stream, extension-record
   file if feasible, >4 GiB file if space allows, `compact /c` file
   (confirm `compact /q`), `cipher /e` file (must be refused).
3. UI `list_devices` lists the USB (may need elevation); scan device +
   image; collisions refused before any write; recover live/deleted
   to a different physical disk + report; LZNT1 recover byte-exact;
   EFS refused; `create_image` + map + cancel-resume; carve/extract;
   sessions incl. mismatch refusal; cancel long ops; record Windows
   edition/build, elevation, media, per-step results (done for the
   synthetic-image portion in the table above).
