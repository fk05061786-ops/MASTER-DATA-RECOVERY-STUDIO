# Windows CI artifact (Tauri release build)

## Downloading

1. Open the repository on GitHub → **Actions** → the CI run for the commit.
2. In the run summary, under **Artifacts**, download **`mdrs-tauri-windows-x64`**
   (zip, retained 14 days).
3. Unzip. Contents (paths as produced by `tauri build`):
   - `mdrs-tauri.exe` — portable release binary (no installer).
   - `bundle/msi/*.msi` and/or `bundle/nsis/*-setup.exe` — installers, when the
     bundlers succeed on the runner. The portable `.exe` is the reliable fallback.

The Windows job builds this only after `ui/dist` is built, `mdrs-tauri` unit tests
pass, and the debug build succeeds (`npm --prefix ui exec -- tauri build --target
x86_64-pc-windows-msvc`). The separate `mdrs-cli-windows-x64` artifact (CLI binary)
is unchanged.

## ⚠️ Unverified on real Windows hardware

CI proves the bundle **compiles and links** on a `windows-latest` runner. It does
**not** prove runtime behavior. Nothing in this artifact has been executed on a
physical Windows machine through this workflow, and under `proot` no Windows code
executes at all — treat the download as **unverified** until you run through the
hardware checklist in `docs/UI-ENGINE-BRIDGE.md` §5 on a real Windows machine
(device listing, read-only scan/recover/image on physical media, cancel/progress,
installer launch). Known caveats:

- The bundle is **unsigned** — Windows SmartScreen will warn; that is expected
  for CI artifacts, not a malware indicator. Verify the zip came from this repo's
  Actions run before running it.
- `PhysicalDriveN` access may require elevation on some systems; removable media
  usually works as a standard user. Sources are always opened read-only.
- Requires the Microsoft Edge WebView2 runtime (preinstalled on Windows 10/11;
  the NSIS installer can bootstrap it).

Safety reminder: recovery destinations must never be on the source
image/device — the bridge refuses such outputs before writing anything.
