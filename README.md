# MASTER DATA RECOVERY STUDIO

Independent data recovery engine in Rust (early development).

Safety rules: sources are opened read-only; recovery output must be a
separate, non-existing file; recovered deleted files are never claimed verified.

Crates: `ports` (read-only device), `engine` (FAT32), `cli` (scan/recover).

    cargo test
    cargo run -p mdrs-cli -- scan <image>
    cargo run -p mdrs-cli -- recover <image> <path-from-scan> <output-file>
