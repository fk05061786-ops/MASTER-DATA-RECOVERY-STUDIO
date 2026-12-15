# Repository Reference Audit

Evaluation date: December 2026.

This document records a **license and suitability audit** of well-known
open-source forensic/recovery projects that were considered as references while
designing MDrs. The audit is evaluation-only: MDrs is an original Rust
implementation written from documented on-disk format structures (FAT32, exFAT,
NTFS, and common file signatures). **Zero code from any project below was
copied, translated, or linked.** Exact upstream versions and license texts must
be re-verified against the upstream projects before any future adoption; the
summaries below are deliberately conservative.

| Project | What it does | License family (verify upstream) | Windows support | License risk for MDrs | Decision |
|---|---|---|---|---|---|
| TestDisk / PhotoRec (CGSecurity) | Partition repair and file carving/recovery | GNU GPL (v2-or-later family) — strong copyleft | Yes (upstream Windows builds exist) | **High.** GPL copyleft would impose copyleft obligations on any distributed work incorporating its code; incompatible with MDrs's permissive dependency posture | Not adopted. Reference only; no code copied |
| The Sleuth Kit (libtsk) | Forensic file-system analysis library | Mixed historical heritage (IBM Public License 1.0 components alongside GPL-covered parts) — **requires upstream legal verification** before any use | Yes (Windows support exists upstream) | **Medium–high / uncertain.** Mixed licensing makes compliance non-trivial; do not adopt without a dedicated legal review | Not adopted. Reference only; no code copied |
| libewf | Expert Witness Format (E01) image library | GNU LGPL (v2.1-or-later family) — weak copyleft | Yes (upstream and third-party Windows builds) | **Medium.** LGPL obligations (relinking, notices) would apply if linked; MDrs does not need E01 support (raw `.img/.dd/.raw` only) | Not adopted. No code copied or linked |
| libfsntfs | NTFS file-system library | GNU LGPL (v3-or-later family) — weak copyleft | Yes (upstream Windows builds exist) | **Medium.** Same LGPL considerations as libewf; MDrs implements its own read-only NTFS parser/recovery in Rust | Not adopted. No code copied or linked |

## Conclusions

- No GPL-, AGPL-, or LGPL-licensed code is included in MDrs. The full
  dependency inventories in [TAURI-LICENSES.md](TAURI-LICENSES.md) and
  [UI-LICENSES.md](UI-LICENSES.md) flag **no** GPL/AGPL/LGPL packages, and
  [SBOM.md](SBOM.md) lists every locked Cargo and npm dependency.
- FAT32, exFAT and NTFS handling, carving, imaging and session logic in
  `crates/engine` are original Rust implementations. Their behaviour was
  validated against synthetic test images (see [STATUS.md](STATUS.md)).
- If E01 support or a replacement NTFS parser is ever wanted, re-audit the
  upstream license at that time and complete the corresponding legal review
  before adding any dependency.
