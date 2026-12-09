# Status (milestone M1, FAT32 only)

## Verified (Linux ARM / Termux, disk image files only)
- FAT32 boot sector, directory entries, cluster chains, recursive scan
- Live + deleted recovery on a real mkfs.fat image (SHA-256 matched)
- Source/destination conflict checks, create_new output
- 26 engine + 4 ports tests, clippy -D warnings, fmt clean

## NOT verified / not done
- Anything on Windows (no Windows build, no physical device access)
- Long file names (LFN), exFAT, NTFS, file carving, deep scan
- Fragmented or overwritten deleted files (guess may be wrong)
- UI (Tauri/React), licensing, installer, SBOM, legal review
- Fuzzing beyond simple random-input tests
