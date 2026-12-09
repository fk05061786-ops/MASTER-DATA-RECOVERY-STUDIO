# Status (milestone M3 in progress; FAT32 recovery + exFAT detection/parsing)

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
- 64 engine + 25 ports + 6 engine E2E + 6 CLI unit + 3 CLI binary tests (104 total),
  clippy -D warnings, fmt clean
- Windows-compatible `FileDevice::read_at` (cfg-gated unix/windows paths)
- `cargo check --workspace --target x86_64-pc-windows-msvc` passes (compile-only)

## Added, not yet exercised
- CI workflow `.github/workflows/ci.yml` (fmt/clippy/test on ubuntu + windows runners);
  no git remote configured yet, so it has never run
- Real physical-device open via `scan --device` / `recover --device`
  (proot EACCES on `/sys` and `/proc`; `/dev` nodes not available in this environment)
- exFAT full scan/recover (FAT chain walk, directory tree walk, file content recovery) — Step 2+

## NOT verified / not done
- Anything on Windows hardware or physical devices (no Windows build executed locally,
  no physical device access); cross-target check attempted separately if toolchain allows
- exFAT recovery (only detection + boot/directory parsing so far), NTFS beyond detection
- File carving, deep scan
- Fragmented or overwritten deleted files (guess may be wrong)
- exFAT upcase-table name hash (checksum_ok flag only; hash not verified)
- UI (Tauri/React), licensing, installer, SBOM, legal review
- Fuzzing beyond simple random-input tests
