# Status (milestone M1, FAT32 only)

## Verified (Linux ARM / Termux, disk image files only)
- FAT32 boot sector, directory entries, long file names (LFN), cluster chains, recursive scan
- Live + deleted recovery on a real mkfs.fat image (SHA-256 matched)
- Source/destination conflict checks, create_new output
- 33 engine + 4 ports tests, clippy -D warnings, fmt clean
- Windows-compatible `FileDevice::read_at` (cfg-gated unix/windows paths)

## Added, not yet exercised
- CI workflow `.github/workflows/ci.yml` (fmt/clippy/test on ubuntu + windows runners);
  no git remote configured yet, so it has never run

## NOT verified / not done
- Anything on Windows hardware or physical devices (no Windows build executed locally,
  no physical device access); cross-target check attempted separately if toolchain allows
- exFAT, NTFS, file carving, deep scan
- Fragmented or overwritten deleted files (guess may be wrong)
- UI (Tauri/React), licensing, installer, SBOM, legal review
- Fuzzing beyond simple random-input tests
