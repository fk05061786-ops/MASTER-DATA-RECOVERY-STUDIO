# Third-Party Notices

MDrs (this repository) is original code: the Rust workspace crates
(`mdrs-ports`, `mdrs-engine`, `mdrs-cli`), the Tauri shell (`mdrs-tauri`), and
the React UI in `ui/` were written for this project. No code was copied from
TestDisk/PhotoRec, The Sleuth Kit, libewf, libfsntfs, or any other
GPL/LGPL-licensed project (see [docs/REPO-REFERENCE-AUDIT.md](docs/REPO-REFERENCE-AUDIT.md)).

The software depends on third-party libraries under permissive licenses
(predominantly MIT and/or Apache-2.0). Full inventories:

- [docs/SBOM.md](docs/SBOM.md) — every locked Cargo and npm dependency
  (name, version, source), generated from the lockfiles.
- [docs/TAURI-LICENSES.md](docs/TAURI-LICENSES.md) — per-package licenses for
  the Tauri/Rust tree (226 unique `x86_64-pc-windows-msvc` packages;
  no GPL/AGPL/LGPL packages flagged).
- [docs/UI-LICENSES.md](docs/UI-LICENSES.md) — per-package licenses for the
  npm/UI tree.

## Required attributions

- **caniuse-lite** (transitive npm dependency, used by the build tooling):
  Copyright (c) 2026 Adam Argyle, Alex Carpenter, and contributors — licensed
  under the Creative Commons Attribution 4.0 International License (CC-BY-4.0),
  https://creativecommons.org/licenses/by/4.0/. Source data: Jake Archibald
  and contributors. This notice satisfies the attribution requirement for
  redistribution of builds containing caniuse-lite.

All third-party packages remain under their own licenses; see the linked
license inventories for the exact SPDX identifier of each package. If you
redistribute MDrs binaries, include this notice together with the license
texts of the MIT/Apache-2.0 components as recorded in the inventories above.
