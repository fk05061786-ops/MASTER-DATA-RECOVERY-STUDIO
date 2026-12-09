# Status (milestone M2 in progress; FAT32 only)

## Verified (Linux ARM / Termux)
- M1: FAT32 boot sector, directory entries, long file names (LFN), cluster chains, recursive scan
- M1: Live + deleted recovery on a real mkfs.fat image (SHA-256 matched)
- M1: Source/destination conflict checks, create_new output
- M2 Step 1: Read-only storage discovery (Linux sysfs/proc, Windows IOCTLs) + `mdrs-cli list`
- M2 Step 2: Discovery id -> read-only open (`resolve_device_id` / `open_selection` / `WindowDevice`)
  + `mdrs-cli scan --device <id>` + synthetic E2E (fixture disk image only)
- 33 engine + 25 ports + 5 engine E2E tests, clippy -D warnings, fmt clean
- Windows-compatible `FileDevice::read_at` (cfg-gated unix/windows paths)
- `cargo check --workspace --target x86_64-pc-windows-msvc` passes (compile-only)

## Added, not yet exercised
- CI workflow `.github/workflows/ci.yml` (fmt/clippy/test on ubuntu + windows runners);
  no git remote configured yet, so it has never run
- Real physical-device open via `scan --device` (proot EACCES on `/sys` and `/proc`;
  `/dev` nodes not available in this environment)

## NOT verified / not done
- Anything on Windows hardware or physical devices (no Windows build executed locally,
  no physical device access); cross-target check attempted separately if toolchain allows
- exFAT, NTFS, file carving, deep scan
- Fragmented or overwritten deleted files (guess may be wrong)
- UI (Tauri/React), licensing, installer, SBOM, legal review
- Fuzzing beyond simple random-input tests
- M2 Step 3: recover path on devices (only scan is wired for `--device`)
