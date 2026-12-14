# Status (milestone M6 in progress; FAT32 + exFAT + NTFS recovery incl. extension records + carving + disk imaging)

## Verified (Linux ARM / Termux)
- M1: FAT32 boot sector, directory entries, long file names (LFN), cluster chains, recursive scan
- M1: Live + deleted recovery on a real mkfs.fat image (SHA-256 matched)
- M1: Source/destination conflict checks, create_new output
- M2 Step 1: Read-only storage discovery (Linux sysfs/proc, Windows IOCTLs) + `mdrs-cli list`
- M2 Step 2: Discovery id -> read-only open (`resolve_device_id` / `open_selection` / `WindowDevice`)
  + `mdrs-cli scan --device <id>` + synthetic E2E (fixture disk image only)
- M2 Step 3: `mdrs-cli recover --device <id> <path> <out>` reuses discovery/window open,
  source/destination conflict refusal (device + parent-disk paths), create_new output,
  size check; synthetic tests (conflict, create_new, recover-through-window E2E, binary CLI)
- M3 Step 1: `FilesystemKind` (`fat32`/`exfat`/`ntfs`/`unknown`) via `detect_filesystem`
  + `mdrs-cli detect <image>` (first 512 bytes, read-only)
- M3 Step 1: exFAT boot sector validation (magic, 0x55AA, zero reserved, bps/spc bounds,
  single FAT, heap/FAT/cluster geometry with checked u64 math)
- M3 Step 1: exFAT directory entry sets (file/stream/name, live+deleted, secondary cap,
  VDL≤size, set checksum with bytes 2–3 zeroed, hostile-name sanitization, incomplete sets dropped)
- M3 Step 2: exFAT FAT chain walking (`follow_chain`) — 28-bit entries, free/bad/EOC handling,
  cluster bounds (2..=cluster_count+1), cycle detection via visited-length cap,
  corrupt-chain errors (BadClusterInChain, ChainLoop, InvalidCluster)
- M3 Step 2: exFAT directory tree scan (`exfat_scan::scan`) — live+deleted file entries,
  live-dir recursion, depth cap (16) + entry cap (100_000), broken-subdir non-fatal,
  loop-safe via visited set; `ScanResult.size` widened to u64 for >4 GiB exFAT files
- M3 Step 2: `mdrs-cli scan <image>` / `scan --device <id>` detect-then-dispatch
  (fat32 vs exfat vs ntfs vs unknown)
- M3 Step 3: exFAT file content recovery — `exfat_recover::recover_live` (chain walk)
  + `recover_deleted_contiguous_guess` (best-effort, u64 sizes, hostile-size guards,
  `ChainTooShort`/`SizeTooLarge` errors); CLI `recover` detects target FS via shared
  `open_target()` and dispatches per-FS + per-confidence (exFAT arms use u64 size directly,
  FAT32 arms keep the 4 GiB limit); deleted output still prints "NOT verified";
  `recover --device` exFAT branch compile-verified only (discovery unavailable in proot),
  its detect logic covered by `open_target` unit tests
- M3 Step 4: NTFS boot sector/BPB validation (`ntfs::parse_boot_sector`: magic, 0x55AA,
  bps/spc bounds, cluster/MFT geometry with checked math) + MFT record parsing
  (`ntfs_mft`: fixups against pristine buffer, attribute walk with bounds/alignment caps,
  resident `$FILE_NAME` + non-resident `$DATA` runs with signed-delta decode and
  checked-add LCNs, hostile-name sanitization, record/attribute/run caps so corrupt
  input never panics) + `ntfs_scan::scan` (MFT table via `$DATA` runs, parent-chain
  path building with cycle/depth caps, live + deleted entries, Win32-name ranking,
  broken parents/corrupt records skipped not fatal); CLI `scan` NTFS arm dispatches
  through shared `scan_results` (boot parse first, then scan; "not supported" only
  for `recover`)
- M3 Step 5: NTFS file content recovery — `ntfs_recover::recover_live` /
  `recover_deleted` (resident inline $DATA + non-resident runlists with sparse
  zero-fill; run/size caps and consumed-run bounds pre-validated so failures
  write nothing); parser captures resident bytes and skips compressed/encrypted
  $DATA; CLI `recover` / `recover --device` NTFS dispatch via `Target::Ntfs` +
  `load_records`/`locate_by_path`; deleted NTFS (incl. resident) stays
  BestEffortGuess/unverified; engine image tests + CLI binary tests on the
  existing fixture (LIVE/GONE/CHILD + deleted-resident DEAD)
- M4 Step 1: NTFS extension records + `$ATTRIBUTE_LIST` (0x20) — parser captures
  resident/non-resident attribute lists (entry-capped, bounds-checked); scan resolves
  $FILE_NAME/$DATA across extension records (visited-set cycle guard, seq/in-table
  checks, emit-once at the base record, corrupt-list base-only fallback); recovery
  extracts extension-located $DATA (resident inline + runlists) through the same
  pre-validation-before-write core; deleted extension files stay
  BestEffortGuess/unverified; engine + CLI binary tests on extension fixtures
- M4 Step 2: NTFS named $DATA streams — parser captures sanitized stream names
  (`:` mapped to `_`, corrupt names skip only that stream, compressed/encrypted
  refused); scan lists one row per stream (`path:stream`, unnamed unchanged) for
  base and extension-resolved records; `recover` extracts the named stream via
  `locate_stream_path` (unknown stream refused, never falls back to unnamed);
  deleted named streams stay BestEffortGuess/unverified
- M4 Step 3: NTFS $I30 index orphan recovery — $INDEX_ROOT/$INDEX_ALLOCATION
  parsing (INDX fixups, entry/block caps, corrupt blocks skipped not fatal);
  scan rescues index-only and deleted-in-index entries the MFT parent-chain
  walk cannot reach, deduped against MFT rows (MFT walk wins), with seq and
  parent validation (dangling/wrong-seq refs produce no row); rescued deleted
  files stay BestEffortGuess/unverified and recover via the identical path
- M4 Step 4: deep scan / carving (spike-approved design) — whole-device streaming
  signature scan (1 MiB chunks, 64 MiB hit cap, 10,000-hit cap) for PNG
  (IHDR+IEND), JPEG (FFD8FF..FFD9) and PDF (%PDF-..%%EOF); truncated candidates
  without a footer in cap are dropped; `carve` subcommand lists hits as
  `CARVED (unverified signature hit)` and extracts by re-validated offset with
  conflict/`create_new` rules; carved output is always NOT verified
- M4 Step 5 (subset): exFAT upcase-hash verification + deterministic fuzz corpus —
  stream-entry name hashes captured; up-case table located from the root entry,
  bounds/cap/cluster-checked, table-checksum-verified (32-bit rotate-add) before
  use; rotate-left-5 name hash computed over up-cased names; Live requires set
  checksum OK and (when a usable table exists) hash match — mismatches list as
  BestEffortGuess, never Live; seeded in-tree fuzz corpus (fixed xorshift seeds)
  drives all boot/record/dir parsers, scan entrypoints and the carver asserting
  no-panic on garbage
- M6 Step 1: disk imaging — `imaging::image_device` copies a read-only source in
  1 MiB blocks with bounded per-sector retries, zero-fills unreadable sectors and
  records them in a resumable plain-text map (`offset length good|bad`, saved per
  block atomically); resume continues from the first unfinished range; success is
  reported only after output size and SHA-256 of all good ranges verify against
  the source; CLI `image <source> <output.img> [--map <file>]` (file or
  `--device`) prints totals, bad-sector count and a COMPLETE verdict
- M6 Step 2: scan sessions + recovery reports — versioned plain-text sessions
  (source size + SHA-256 of first 1 MiB identity, capped/validated on load,
  atomic save) for FAT32/exFAT/NTFS/carve entries; `scan --save-session` /
  `--load-session` (image + `--device`, source-mismatch refused without
  rescanning); `recover --load-session` extracts from session entries
  (incl. carved offsets) and `--report` appends a sanitized per-file report
  (source/output paths, size, output SHA-256, LIVE / BEST-EFFORT UNVERIFIED /
  CARVED UNVERIFIED label, error) on success and failure alike
- M6 Step 3: cancellation + progress hooks — std-only `CancelToken`
  (`Arc<AtomicBool>`, no new dependency) and `ProgressSink` threaded through
  imaging, FAT32/exFAT/NTFS scan walks, carve scan/extract and all recover
  copy loops; cancelled ops return typed `Cancelled` errors, imaging stays
  resumable via its map, recover removes partial output, reports record
  `CANCELLED`, scans never present partial results as complete; CLI Ctrl-C
  via dependency-free `signal(2)`/console-handler FFI prints
  "cancelled, state saved/resumable"
- 248 engine + 25 ports + 6 engine E2E + 5 fuzz corpus + 13 CLI unit + 31 CLI binary tests (328 total),
  clippy -D warnings, fmt clean
- Windows-compatible `FileDevice::read_at` (cfg-gated unix/windows paths)
- `cargo check --workspace --target x86_64-pc-windows-msvc` passes locally
  (compile-only under proot; no Windows hardware execution). `cargo build` for
  the same target cannot link under proot (no MSVC SDK/link.exe; lld-link lacks
  the Windows import libraries) — the CI windows job performs the real build
- M4 Step 5 (CI): GitHub Actions workflow hardened to the four standing gates —
  Linux job runs fmt check, clippy `-D warnings`, `cargo test --workspace` and a
  windows-msvc compile check; Windows job runs tests and a full
  `cargo build --workspace --target x86_64-pc-windows-msvc` on a real runner

## Added, not yet exercised
- CI workflow `.github/workflows/ci.yml` (four gates; see Verified) has never
  run: no git remote configured yet
- Real physical-device open via `scan --device` / `recover --device`
  (proot EACCES on `/sys` and `/proc`; `/dev` nodes not available in this environment)

## M7: Windows runtime validation (synthetic images)
- Executed 2026-12-14 on a physical Windows 10 host (build 26300, non-admin)
  with the downloaded CI run #23 (`0402f61`) and run #22 (`23814c5`) binaries:
  50 PASS / 1 FAIL per CLI binary — read-only source integrity (SHA-256
  unchanged), collision/create_new refusals, scan/recover(+report),
  create_image+resume, carve/extract, session save/load + `verify_source`
  mismatch refusal, NTFS u64 `first_cluster`, bounded LZNT1, encrypted-NTFS
  recovery refusal. Sole FAIL: non-elevated `list_devices` enumerated zero
  devices. Full per-check table + SHA-256s: `docs/M7-VALIDATION.md`.
  Physical-device flows, in-GUI flows, installer, and real generated
  LZNT1/EFS media remain unverified.

## NOT verified / not done
- Physical devices and in-GUI hardware flows (synthetic-image Windows
  runtime validation is done — see M7 above; no physical media was opened)
- NTFS: compressed/encrypted $DATA is not decoded (skipped
  at parse; recovery reports unsupported); `ScanResult.first_cluster` is u32
  (LCNs ≥ 2^32 show truncated in scan output — NTFS recovery uses the MFT
  record directly, not `first_cluster`); deleted clusters may have been reused,
  so best-effort output can be wrong
- Carving limits: signatures v1 are PNG/JPEG/PDF only; whole-device scan includes
  allocated areas, so live-file payloads and embedded JPEG thumbnails can produce
  false-positive hits; fragmented files carve truncated — carved output is never
  verified
- Fragmented or overwritten deleted files (guess may be wrong)
- exFAT name hash is verified only when a usable upcase table is present (valid
  table checksum, in-bounds clusters, within cap); otherwise `hash_ok` is None
  and names rely on the directory-set checksum alone
- UI (Tauri/React), licensing, installer, SBOM, legal review
- Coverage-guided fuzzing (cargo-fuzz) beyond the in-tree deterministic corpus

## CI (GitHub Actions)
- linux + windows-latest jobs pass (commit d59e99c): fmt, clippy, tests, MSVC build
- Windows physical-device access testing: NOT done (synthetic-image runtime
  validation on a real Windows host: done, see M7 above)

## M8: Legal / Licensing
- `caniuse-lite` (transitive via Vite/React toolchain) is **CC-BY-4.0** — attribution required in `NOTICE` file (not yet added).
