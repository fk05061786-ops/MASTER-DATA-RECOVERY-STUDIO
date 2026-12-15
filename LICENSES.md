# Licensing

## This repository's own code

As of this commit, **no `LICENSE` file exists at the repository root**, and the
workspace crates (`mdrs-ports`, `mdrs-engine`, `mdrs-cli`, `mdrs-tauri`) carry
no `license` field in their manifests (their license metadata is `UNKNOWN`).
Accordingly, no redistribution license is granted for the project's own code
by this repository as-is — all rights are reserved by the respective authors
until a license file is added. (This mirrors the "M8 Legal" item tracked in
[docs/STATUS.md](docs/STATUS.md).) Do not assume an SPDX license for the
project's own code.

## Third-party dependencies

Everything MDrs depends on is under its own separate license. Summary:

- **Rust crates** (Tauri 2 shell, `serde`, `windows`, `libc`, and their
  transitive closure): predominantly **MIT OR Apache-2.0**; the full
  per-package table with SPDX identifiers is in
  [docs/TAURI-LICENSES.md](docs/TAURI-LICENSES.md), which flags no
  GPL/AGPL/LGPL packages.
- **npm packages** (React 19, Vite, TypeScript, `@tauri-apps/api`, …):
  predominantly **MIT**, TypeScript under **Apache-2.0**, and `caniuse-lite`
  under **CC-BY-4.0** (attribution in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md));
  full table in [docs/UI-LICENSES.md](docs/UI-LICENSES.md).
- Complete locked inventories: [docs/SBOM.md](docs/SBOM.md).

Reference projects evaluated for suitability (TestDisk/PhotoRec, The Sleuth
Kit, libewf, libfsntfs) were **not adopted** and no code was copied from them;
see [docs/REPO-REFERENCE-AUDIT.md](docs/REPO-REFERENCE-AUDIT.md).
