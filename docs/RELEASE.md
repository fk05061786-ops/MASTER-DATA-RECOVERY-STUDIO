# Release packaging & SHA-256 verification

Current state: **v0.1.0 development builds from CI — not a signed public
release.** Windows runtime validation (M7) is still pending; see below.

## Milestones

| Milestone | Commit(s) | State |
|---|---|---|
| M5 — Tauri 2 bridge: all commands (`list_devices`, `scan`, `recover`, `create_image`, `carve`, `extract_carve`, sessions incl. `recover_from_session`) + UI | `ca2bc4d`, `ba78377`, `23dd68b` | Done; unit tests pass on Linux and on the windows-latest CI runner |
| M6 — engine hardening: `first_cluster` widened to `u64`, bounded LZNT1 decompression (encrypted NTFS still refused) | `23814c5` | Done; unit tests pass on Linux and on the windows-latest CI runner |
| M7 — validation on a real Windows machine | — | **Pending execution** (see `docs/M7-VALIDATION.md`) |
| M8 — this release/checksum documentation | this commit | Done (documentation only) |

Verified at M6/M8 time: CI run #22 (`23814c5`) is green — `linux`, `ui`,
and `windows` jobs all success, including `mdrs-tauri` unit tests executed
on the Windows runner and the Tauri release bundle build. **Nothing has
been executed on physical Windows hardware through this workflow.** Under
Termux/`proot`, Windows code does not execute at all (compile-check only).

## What ships today

Every green `master` CI run uploads two artifacts (14-day retention):

- `mdrs-tauri-windows-x64` — zip containing the portable `mdrs-tauri.exe`
  plus `bundle/msi/*.msi` / `bundle/nsis/*-setup.exe` installers when the
  bundlers succeed. Unsigned: expect a SmartScreen warning.
- `mdrs-cli-windows-x64` — zip containing the release `mdrs-cli.exe`.

Download steps: see `docs/WINDOWS-CI-ARTIFACT.md`.

## SHA-256 verification

Record the hash **when you download**, from the GitHub run page context
(confirm the run is #22/`23814c5` or a later green run on `master`), then
verify on the machine that will run the binary:

```powershell
# PowerShell (Windows)
Get-FileHash .\mdrs-tauri-windows-x64.zip -Algorithm SHA256
Get-FileHash .\mdrs-cli-windows-x64.zip -Algorithm SHA256
# after unzipping:
Get-FileHash .\mdrs-tauri.exe -Algorithm SHA256
Get-FileHash .\mdrs-cli.exe -Algorithm SHA256
```

```bash
# Linux / macOS equivalent
sha256sum mdrs-tauri-windows-x64.zip mdrs-cli-windows-x64.zip
sha256sum mdrs-tauri.exe mdrs-cli.exe   # after unzipping
```

Notes:

- Hash the downloaded zip first (transfer integrity), then the extracted
  `.exe` (execution integrity). A mismatch at either step means: do not
  run it; re-download and compare again.
- No canonical hashes are published in this repo yet — the trusted value
  is the one you compute at download time from the official run. (M7 must
  record the first canonical pair; see `docs/M7-VALIDATION.md`.)
- Requires the Microsoft Edge WebView2 runtime (preinstalled on
  Windows 10/11; the NSIS installer can bootstrap it).

## Reproducing a release build

```bash
cargo fmt --all -- --check
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo check --workspace --target x86_64-pc-windows-msvc   # compile-only under proot
cargo test --manifest-path src-tauri/Cargo.toml            # on a real Windows host
cd ui && npm run build
npm --prefix ui exec -- tauri build --target x86_64-pc-windows-msvc  # Windows host
```

Versions live in four places, all currently `0.1.0` — bump together:
root `Cargo.toml` `[workspace.package]`, `src-tauri/Cargo.toml`,
`src-tauri/tauri.conf.json` (`productName: mdrs`), and `ui/package.json`
(`mdrs-ui`). Crates are `publish = false` (no crates.io release).

## M7 pending — read before trusting a build

Real-Windows validation has **not** been executed. Remaining unverified:
GUI flows, physical-device discovery/open (incl. non-admin
`PhysicalDriveN`), read-only enforcement on real media, installer launch,
progress/cancel on hardware, named-stream/extension-record recovery on
real NTFS volumes, >4 GiB files, LZNT1 recovery of a genuine
Windows-compressed file, and EFS-encrypted refusal on a real file.
Full checklist and blockers (artifact download auth, venue) are in
`docs/M7-VALIDATION.md`; test criteria in `docs/UI-ENGINE-BRIDGE.md` §5.

## Known gaps

- No `LICENSE` file and no `license` metadata in any `Cargo.toml` or
  `ui/package.json` — decide a license before any public release.
- Binaries are unsigned (no code-signing cert); SmartScreen warnings
  are expected for CI artifacts.
- `src-tauri` bundle icons are 8-bit RGB PNGs: the Tauri crate compiles
  on Windows (uses `icon.ico`) but `generate_context!` panics
  "icon is not RGBA" when building on Linux — pre-existing, unrelated
  to Windows releases.
