# MASTER DATA RECOVERY STUDIO

Independent data recovery engine in Rust (early development).

Safety rules: sources are opened read-only; recovery output must be a
separate, non-existing file; recovered deleted files are never claimed verified.

`recover` also works on NTFS volumes (live and deleted files, resident and
non-resident data, including $DATA located in extension records via
`$ATTRIBUTE_LIST`). Deleted NTFS files reuse their retained runlist and are
always reported best-effort/unverified — never treat them as verified.
LZNT1-compressed NTFS data is recovered with bounded decompression;
encrypted data is refused. Files reachable only through a
directory index ($I30) are also listed; deleted ones stay unverified.
Named $DATA streams are listed and recovered with `path:stream` syntax.
`image` copies a whole image/device read-only to a new file with a resumable
bad-sector map (unreadable sectors zero-filled and recorded); completion is
only claimed after size + SHA-256 verification of the good ranges.
`carve` deep-scans a whole image/device for PNG/JPEG/PDF signatures and extracts
hits by offset; carved output is signature-based and always unverified (false
positives and truncated fragmented files are possible). exFAT `scan` verifies
up-case name hashes when a valid up-case table is present (mismatches list
best-effort, never Live). Scan sessions (`--save-session`/`--load-session`)
skip rescanning when the source identity matches, and `--report` writes a
per-file recovery report (size, SHA-256 of output, unverified labels).
Long operations (imaging, scan, recover, carve) support cooperative
Ctrl-C cancellation with resumable/cleanly-marked state.

Crates: `ports` (read-only device + discovery), `engine` (FAT32 incl. long file names,
filesystem detection, exFAT boot sector + directory entries + FAT chain walk + directory scan
+ content recovery, NTFS boot sector + MFT record parsing + directory scan + content recovery (resident + non-resident runlists)), `cli`
(list/detect/scan/recover/carve/image).

    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test
    cargo run -p mdrs-cli -- list
    cargo run -p mdrs-cli -- detect <image>
    cargo run -p mdrs-cli -- scan <image>
    cargo run -p mdrs-cli -- scan --device <id-from-list>
    cargo run -p mdrs-cli -- scan <image> --save-session <file>
    cargo run -p mdrs-cli -- scan <image> --load-session <file>
    cargo run -p mdrs-cli -- recover <image> <path-from-scan> <output-file>
    cargo run -p mdrs-cli -- recover --device <id-from-list> <path-from-scan> <output-file>
    cargo run -p mdrs-cli -- recover <image> <path-from-scan> <output-file> --load-session <file> --report <file>
    cargo run -p mdrs-cli -- carve <image>
    cargo run -p mdrs-cli -- carve <image> <offset-from-list> <output-file>
    cargo run -p mdrs-cli -- carve --device <id-from-list> <offset-from-list> <output-file>
    cargo run -p mdrs-cli -- image <source-image-or-device> <output.img> [--map <file>]
    cargo run -p mdrs-cli -- image --device <id-from-list> <output.img> [--map <file>]

CI: `.github/workflows/ci.yml` runs fmt, clippy `-D warnings`, and
`cargo test --workspace` on Linux, plus a windows-msvc compile check there and
a full test + `cargo build --workspace --target x86_64-pc-windows-msvc` on a
Windows runner (the workflow has not run yet — no remote is configured).
Status details: `docs/STATUS.md`.
