# Software Bill of Materials (SBOM)

Generated 2026-12-15 from the lockfiles in this repository. This file inventories every locked dependency (name, version, source). License texts are recorded in the companion files [TAURI-LICENSES.md](TAURI-LICENSES.md) (Rust/Tauri tree, generated from `cargo metadata`, 226 unique `x86_64-pc-windows-msvc` packages, **no GPL/AGPL/LGPL packages flagged**) and [UI-LICENSES.md](UI-LICENSES.md) (full npm license table). Direct-dependency licenses are also listed below; for all other (transitive) packages, consult the authoritative tables in those two files and each upstream package's LICENSE file — licenses are not guessed here.

## Direct dependencies (with licenses)

### Cargo (Rust)

| Package | Used by | License (SPDX) |
|---|---|---|
| serde | tauri lock | MIT OR Apache-2.0 |
| tauri | Tauri shell (src-tauri) | MIT OR Apache-2.0 |
| windows | mdrs-ports (cfg windows) | MIT OR Apache-2.0 |
| libc | mdrs-ports (cfg unix) | MIT OR Apache-2.0 |

### npm (UI)

| Package | License (SPDX) |
|---|---|
| react | MIT |
| react-dom | MIT |
| vite | MIT |
| @vitejs/plugin-react | MIT |
| typescript | Apache-2.0 |
| @tauri-apps/api | MIT OR Apache-2.0 |

## Inventory: root workspace Cargo.lock

Covers the `mdrs-ports`, `mdrs-engine` and `mdrs-cli` workspace crates.

| Package | Version | Source |
|---|---|---|
| mdrs-cli | 0.1.0 | workspace (local path) |
| mdrs-engine | 0.1.0 | workspace (local path) |
| mdrs-ports | 0.1.0 | workspace (local path) |
| proc-macro2 | 1.0.107 | registry+https://github.com/rust-lang/crates.io-index |
| quote | 1.0.47 | registry+https://github.com/rust-lang/crates.io-index |
| syn | 2.0.119 | registry+https://github.com/rust-lang/crates.io-index |
| unicode-ident | 1.0.27 | registry+https://github.com/rust-lang/crates.io-index |
| windows | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-collections | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-core | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-future | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-implement | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-interface | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-link | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-numerics | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-reference | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-result | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-strings | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-threading | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-time | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |

## Inventory: src-tauri/Cargo.lock

Standalone lock for the `mdrs-tauri` shell crate. Full per-package licenses for the Windows target are in [TAURI-LICENSES.md](TAURI-LICENSES.md).

| Package | Version | Source |
|---|---|---|
| adler2 | 2.0.1 | registry+https://github.com/rust-lang/crates.io-index |
| aho-corasick | 1.1.5 | registry+https://github.com/rust-lang/crates.io-index |
| anyhow | 1.0.105 | registry+https://github.com/rust-lang/crates.io-index |
| async-channel | 2.5.0 | registry+https://github.com/rust-lang/crates.io-index |
| atk | 0.19.0 | registry+https://github.com/rust-lang/crates.io-index |
| atk-sys | 0.19.0 | registry+https://github.com/rust-lang/crates.io-index |
| atomic-waker | 1.1.2 | registry+https://github.com/rust-lang/crates.io-index |
| autocfg | 1.5.1 | registry+https://github.com/rust-lang/crates.io-index |
| base64 | 0.21.7 | registry+https://github.com/rust-lang/crates.io-index |
| base64 | 0.23.1 | registry+https://github.com/rust-lang/crates.io-index |
| bit-set | 0.11.1 | registry+https://github.com/rust-lang/crates.io-index |
| bit-vec | 0.10.2 | registry+https://github.com/rust-lang/crates.io-index |
| bitflags | 2.13.2 | registry+https://github.com/rust-lang/crates.io-index |
| block-buffer | 0.12.2 | registry+https://github.com/rust-lang/crates.io-index |
| block2 | 0.6.2 | registry+https://github.com/rust-lang/crates.io-index |
| bumpalo | 3.20.4 | registry+https://github.com/rust-lang/crates.io-index |
| byteorder | 1.5.1 | registry+https://github.com/rust-lang/crates.io-index |
| bytes | 1.12.2 | registry+https://github.com/rust-lang/crates.io-index |
| cairo-rs | 0.22.11 | registry+https://github.com/rust-lang/crates.io-index |
| cairo-sys-rs | 0.22.9 | registry+https://github.com/rust-lang/crates.io-index |
| camino | 1.2.6 | registry+https://github.com/rust-lang/crates.io-index |
| cargo-platform | 0.3.3 | registry+https://github.com/rust-lang/crates.io-index |
| cargo_metadata | 0.23.1 | registry+https://github.com/rust-lang/crates.io-index |
| cargo_toml | 1.0.1 | registry+https://github.com/rust-lang/crates.io-index |
| cc | 1.14.0 | registry+https://github.com/rust-lang/crates.io-index |
| cesu8 | 1.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| cfb | 0.14.0 | registry+https://github.com/rust-lang/crates.io-index |
| cfg-expr | 0.20.11 | registry+https://github.com/rust-lang/crates.io-index |
| cfg-if | 1.0.5 | registry+https://github.com/rust-lang/crates.io-index |
| combine | 4.6.10 | registry+https://github.com/rust-lang/crates.io-index |
| concurrent-queue | 2.5.0 | registry+https://github.com/rust-lang/crates.io-index |
| const-oid | 0.10.3 | registry+https://github.com/rust-lang/crates.io-index |
| cookie | 0.18.4 | registry+https://github.com/rust-lang/crates.io-index |
| core-foundation | 0.10.1 | registry+https://github.com/rust-lang/crates.io-index |
| core-foundation-sys | 0.8.7 | registry+https://github.com/rust-lang/crates.io-index |
| core-graphics | 0.25.0 | registry+https://github.com/rust-lang/crates.io-index |
| core-graphics-types | 0.2.0 | registry+https://github.com/rust-lang/crates.io-index |
| cpufeatures | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| crc32fast | 1.5.6 | registry+https://github.com/rust-lang/crates.io-index |
| crossbeam-channel | 0.5.17 | registry+https://github.com/rust-lang/crates.io-index |
| crossbeam-utils | 0.8.23 | registry+https://github.com/rust-lang/crates.io-index |
| crypto-common | 0.2.2 | registry+https://github.com/rust-lang/crates.io-index |
| cssparser | 0.38.0 | registry+https://github.com/rust-lang/crates.io-index |
| cssparser-macros | 0.7.1 | registry+https://github.com/rust-lang/crates.io-index |
| ctor | 1.0.14 | registry+https://github.com/rust-lang/crates.io-index |
| darling | 0.24.1 | registry+https://github.com/rust-lang/crates.io-index |
| darling_core | 0.24.1 | registry+https://github.com/rust-lang/crates.io-index |
| darling_macro | 0.24.1 | registry+https://github.com/rust-lang/crates.io-index |
| deranged | 0.5.9 | registry+https://github.com/rust-lang/crates.io-index |
| derive_more | 2.1.1 | registry+https://github.com/rust-lang/crates.io-index |
| derive_more-impl | 2.1.1 | registry+https://github.com/rust-lang/crates.io-index |
| digest | 0.11.3 | registry+https://github.com/rust-lang/crates.io-index |
| dirs | 7.0.0 | registry+https://github.com/rust-lang/crates.io-index |
| dirs-sys | 0.5.0 | registry+https://github.com/rust-lang/crates.io-index |
| dispatch2 | 0.3.1 | registry+https://github.com/rust-lang/crates.io-index |
| displaydoc | 0.2.7 | registry+https://github.com/rust-lang/crates.io-index |
| dlopen2 | 0.8.2 | registry+https://github.com/rust-lang/crates.io-index |
| dlopen2_derive | 0.4.3 | registry+https://github.com/rust-lang/crates.io-index |
| dom_query | 0.30.0 | registry+https://github.com/rust-lang/crates.io-index |
| dpi | 0.1.2 | registry+https://github.com/rust-lang/crates.io-index |
| dtoa | 1.0.11 | registry+https://github.com/rust-lang/crates.io-index |
| dtoa-short | 0.3.5 | registry+https://github.com/rust-lang/crates.io-index |
| dunce | 1.0.5 | registry+https://github.com/rust-lang/crates.io-index |
| dyn-clone | 1.0.20 | registry+https://github.com/rust-lang/crates.io-index |
| embed-resource | 3.0.12 | registry+https://github.com/rust-lang/crates.io-index |
| embed_plist | 1.2.2 | registry+https://github.com/rust-lang/crates.io-index |
| equivalent | 1.0.3 | registry+https://github.com/rust-lang/crates.io-index |
| erased-serde | 0.4.11 | registry+https://github.com/rust-lang/crates.io-index |
| event-listener | 5.4.2 | registry+https://github.com/rust-lang/crates.io-index |
| event-listener-strategy | 0.5.4 | registry+https://github.com/rust-lang/crates.io-index |
| fastrand | 2.5.0 | registry+https://github.com/rust-lang/crates.io-index |
| fdeflate | 0.3.7 | registry+https://github.com/rust-lang/crates.io-index |
| field-offset | 0.3.6 | registry+https://github.com/rust-lang/crates.io-index |
| find-msvc-tools | 0.1.18 | registry+https://github.com/rust-lang/crates.io-index |
| flate2 | 1.1.11 | registry+https://github.com/rust-lang/crates.io-index |
| fnv | 1.0.7 | registry+https://github.com/rust-lang/crates.io-index |
| foldhash | 0.2.0 | registry+https://github.com/rust-lang/crates.io-index |
| foreign-types | 0.5.0 | registry+https://github.com/rust-lang/crates.io-index |
| foreign-types-macros | 0.2.4 | registry+https://github.com/rust-lang/crates.io-index |
| foreign-types-shared | 0.3.1 | registry+https://github.com/rust-lang/crates.io-index |
| form_urlencoded | 1.2.3 | registry+https://github.com/rust-lang/crates.io-index |
| futures-channel | 0.3.34 | registry+https://github.com/rust-lang/crates.io-index |
| futures-core | 0.3.34 | registry+https://github.com/rust-lang/crates.io-index |
| futures-executor | 0.3.34 | registry+https://github.com/rust-lang/crates.io-index |
| futures-io | 0.3.34 | registry+https://github.com/rust-lang/crates.io-index |
| futures-macro | 0.3.34 | registry+https://github.com/rust-lang/crates.io-index |
| futures-sink | 0.3.34 | registry+https://github.com/rust-lang/crates.io-index |
| futures-task | 0.3.34 | registry+https://github.com/rust-lang/crates.io-index |
| futures-util | 0.3.34 | registry+https://github.com/rust-lang/crates.io-index |
| gdk | 0.19.0 | registry+https://github.com/rust-lang/crates.io-index |
| gdk-pixbuf | 0.22.11 | registry+https://github.com/rust-lang/crates.io-index |
| gdk-pixbuf-sys | 0.22.9 | registry+https://github.com/rust-lang/crates.io-index |
| gdk-sys | 0.19.0 | registry+https://github.com/rust-lang/crates.io-index |
| gdkwayland-sys | 0.19.0 | registry+https://github.com/rust-lang/crates.io-index |
| getrandom | 0.3.4 | registry+https://github.com/rust-lang/crates.io-index |
| getrandom | 0.4.4 | registry+https://github.com/rust-lang/crates.io-index |
| gio | 0.22.11 | registry+https://github.com/rust-lang/crates.io-index |
| gio-sys | 0.22.11 | registry+https://github.com/rust-lang/crates.io-index |
| glib | 0.22.11 | registry+https://github.com/rust-lang/crates.io-index |
| glib-macros | 0.22.11 | registry+https://github.com/rust-lang/crates.io-index |
| glib-sys | 0.22.11 | registry+https://github.com/rust-lang/crates.io-index |
| glob | 0.3.4 | registry+https://github.com/rust-lang/crates.io-index |
| gobject-sys | 0.22.9 | registry+https://github.com/rust-lang/crates.io-index |
| gtk | 0.19.0 | registry+https://github.com/rust-lang/crates.io-index |
| gtk-sys | 0.19.0 | registry+https://github.com/rust-lang/crates.io-index |
| gtk3-macros | 0.19.0 | registry+https://github.com/rust-lang/crates.io-index |
| hashbrown | 0.17.2 | registry+https://github.com/rust-lang/crates.io-index |
| heck | 0.5.0 | registry+https://github.com/rust-lang/crates.io-index |
| html5ever | 0.40.1 | registry+https://github.com/rust-lang/crates.io-index |
| http | 1.6.0 | registry+https://github.com/rust-lang/crates.io-index |
| http-body | 1.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| http-body-util | 0.1.5 | registry+https://github.com/rust-lang/crates.io-index |
| httparse | 1.10.1 | registry+https://github.com/rust-lang/crates.io-index |
| hybrid-array | 0.4.16 | registry+https://github.com/rust-lang/crates.io-index |
| hyper | 1.13.1 | registry+https://github.com/rust-lang/crates.io-index |
| hyper-util | 0.1.22 | registry+https://github.com/rust-lang/crates.io-index |
| ico | 0.6.0 | registry+https://github.com/rust-lang/crates.io-index |
| icu_collections | 2.4.0 | registry+https://github.com/rust-lang/crates.io-index |
| icu_locale_core | 2.4.0 | registry+https://github.com/rust-lang/crates.io-index |
| icu_normalizer | 2.4.0 | registry+https://github.com/rust-lang/crates.io-index |
| icu_normalizer_data | 2.4.0 | registry+https://github.com/rust-lang/crates.io-index |
| icu_properties | 2.4.0 | registry+https://github.com/rust-lang/crates.io-index |
| icu_properties_data | 2.4.0 | registry+https://github.com/rust-lang/crates.io-index |
| icu_provider | 2.4.0 | registry+https://github.com/rust-lang/crates.io-index |
| ident_case | 1.0.1 | registry+https://github.com/rust-lang/crates.io-index |
| idna | 1.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| idna_adapter | 1.2.2 | registry+https://github.com/rust-lang/crates.io-index |
| indexmap | 2.15.0 | registry+https://github.com/rust-lang/crates.io-index |
| infer | 0.22.0 | registry+https://github.com/rust-lang/crates.io-index |
| ipnet | 2.12.3 | registry+https://github.com/rust-lang/crates.io-index |
| itoa | 1.0.19 | registry+https://github.com/rust-lang/crates.io-index |
| javascriptcore-rs | 2.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| javascriptcore-rs-sys | 2.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| jni | 0.21.1 | registry+https://github.com/rust-lang/crates.io-index |
| jni-sys | 0.3.1 | registry+https://github.com/rust-lang/crates.io-index |
| jni-sys | 0.4.1 | registry+https://github.com/rust-lang/crates.io-index |
| jni-sys-macros | 0.4.1 | registry+https://github.com/rust-lang/crates.io-index |
| js-sys | 0.3.107 | registry+https://github.com/rust-lang/crates.io-index |
| json-patch | 5.0.0 | registry+https://github.com/rust-lang/crates.io-index |
| jsonptr | 0.8.2 | registry+https://github.com/rust-lang/crates.io-index |
| keyboard-types | 0.8.3 | registry+https://github.com/rust-lang/crates.io-index |
| libc | 0.2.191 | registry+https://github.com/rust-lang/crates.io-index |
| libredox | 0.1.25 | registry+https://github.com/rust-lang/crates.io-index |
| link-section | 0.19.4 | registry+https://github.com/rust-lang/crates.io-index |
| litemap | 0.8.3 | registry+https://github.com/rust-lang/crates.io-index |
| lock_api | 0.4.14 | registry+https://github.com/rust-lang/crates.io-index |
| log | 0.4.35 | registry+https://github.com/rust-lang/crates.io-index |
| markup5ever | 0.40.0 | registry+https://github.com/rust-lang/crates.io-index |
| mdrs-engine | 0.1.0 | workspace (local path) |
| mdrs-ports | 0.1.0 | workspace (local path) |
| mdrs-tauri | 0.1.0 | workspace (local path) |
| memchr | 2.8.4 | registry+https://github.com/rust-lang/crates.io-index |
| memoffset | 0.9.1 | registry+https://github.com/rust-lang/crates.io-index |
| mime | 0.3.18 | registry+https://github.com/rust-lang/crates.io-index |
| miniz_oxide | 0.8.9 | registry+https://github.com/rust-lang/crates.io-index |
| miniz_oxide | 0.9.1 | registry+https://github.com/rust-lang/crates.io-index |
| mio | 1.2.6 | registry+https://github.com/rust-lang/crates.io-index |
| muda | 0.22.2 | registry+https://github.com/rust-lang/crates.io-index |
| ndk | 0.9.0 | registry+https://github.com/rust-lang/crates.io-index |
| ndk-context | 0.1.1 | registry+https://github.com/rust-lang/crates.io-index |
| ndk-sys | 0.6.0+11769913 | registry+https://github.com/rust-lang/crates.io-index |
| new_debug_unreachable | 1.0.6 | registry+https://github.com/rust-lang/crates.io-index |
| num-conv | 0.2.2 | registry+https://github.com/rust-lang/crates.io-index |
| num_enum | 0.7.6 | registry+https://github.com/rust-lang/crates.io-index |
| num_enum_derive | 0.7.6 | registry+https://github.com/rust-lang/crates.io-index |
| objc2 | 0.6.5 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-app-kit | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-cloud-kit | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-core-data | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-core-foundation | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-core-graphics | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-core-image | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-core-location | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-core-text | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-encode | 4.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-exception-helper | 0.1.1 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-foundation | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-io-surface | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-quartz-core | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-ui-kit | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-user-notifications | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| objc2-web-kit | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| once_cell | 1.21.4 | registry+https://github.com/rust-lang/crates.io-index |
| option-ext | 0.2.0 | registry+https://github.com/rust-lang/crates.io-index |
| pango | 0.22.9 | registry+https://github.com/rust-lang/crates.io-index |
| pango-sys | 0.22.11 | registry+https://github.com/rust-lang/crates.io-index |
| parking | 2.2.1 | registry+https://github.com/rust-lang/crates.io-index |
| parking_lot | 0.12.5 | registry+https://github.com/rust-lang/crates.io-index |
| parking_lot_core | 0.9.12 | registry+https://github.com/rust-lang/crates.io-index |
| percent-encoding | 2.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| phf | 0.14.0 | registry+https://github.com/rust-lang/crates.io-index |
| phf_codegen | 0.14.0 | registry+https://github.com/rust-lang/crates.io-index |
| phf_generator | 0.14.0 | registry+https://github.com/rust-lang/crates.io-index |
| phf_macros | 0.14.0 | registry+https://github.com/rust-lang/crates.io-index |
| phf_shared | 0.14.0 | registry+https://github.com/rust-lang/crates.io-index |
| pin-project-lite | 0.2.19 | registry+https://github.com/rust-lang/crates.io-index |
| pkg-config | 0.3.34 | registry+https://github.com/rust-lang/crates.io-index |
| plist | 1.10.5 | registry+https://github.com/rust-lang/crates.io-index |
| png | 0.18.1 | registry+https://github.com/rust-lang/crates.io-index |
| potential_utf | 0.1.6 | registry+https://github.com/rust-lang/crates.io-index |
| powerfmt | 0.2.1 | registry+https://github.com/rust-lang/crates.io-index |
| precomputed-hash | 0.1.1 | registry+https://github.com/rust-lang/crates.io-index |
| proc-macro-crate | 3.5.0 | registry+https://github.com/rust-lang/crates.io-index |
| proc-macro2 | 1.0.107 | registry+https://github.com/rust-lang/crates.io-index |
| quick-xml | 0.42.0 | registry+https://github.com/rust-lang/crates.io-index |
| quote | 1.0.47 | registry+https://github.com/rust-lang/crates.io-index |
| r-efi | 5.3.0 | registry+https://github.com/rust-lang/crates.io-index |
| r-efi | 7.2.0 | registry+https://github.com/rust-lang/crates.io-index |
| raw-window-handle | 0.6.2 | registry+https://github.com/rust-lang/crates.io-index |
| redox_syscall | 0.5.18 | registry+https://github.com/rust-lang/crates.io-index |
| redox_users | 0.5.3 | registry+https://github.com/rust-lang/crates.io-index |
| regex | 1.13.2 | registry+https://github.com/rust-lang/crates.io-index |
| regex-automata | 0.4.19 | registry+https://github.com/rust-lang/crates.io-index |
| regex-syntax | 0.8.12 | registry+https://github.com/rust-lang/crates.io-index |
| reqwest | 0.13.5 | registry+https://github.com/rust-lang/crates.io-index |
| rustc-hash | 2.1.4 | registry+https://github.com/rust-lang/crates.io-index |
| rustc_version | 0.4.1 | registry+https://github.com/rust-lang/crates.io-index |
| rustversion | 1.0.23 | registry+https://github.com/rust-lang/crates.io-index |
| same-file | 1.0.6 | registry+https://github.com/rust-lang/crates.io-index |
| schemars | 0.8.22 | registry+https://github.com/rust-lang/crates.io-index |
| schemars_derive | 0.8.22 | registry+https://github.com/rust-lang/crates.io-index |
| scopeguard | 1.2.0 | registry+https://github.com/rust-lang/crates.io-index |
| selectors | 0.41.0 | registry+https://github.com/rust-lang/crates.io-index |
| semver | 1.0.28 | registry+https://github.com/rust-lang/crates.io-index |
| serde | 1.0.230 | registry+https://github.com/rust-lang/crates.io-index |
| serde-untagged | 0.1.9 | registry+https://github.com/rust-lang/crates.io-index |
| serde_core | 1.0.230 | registry+https://github.com/rust-lang/crates.io-index |
| serde_derive | 1.0.230 | registry+https://github.com/rust-lang/crates.io-index |
| serde_derive_internals | 0.29.1 | registry+https://github.com/rust-lang/crates.io-index |
| serde_json | 1.0.157 | registry+https://github.com/rust-lang/crates.io-index |
| serde_repr | 0.1.21 | registry+https://github.com/rust-lang/crates.io-index |
| serde_spanned | 1.1.3 | registry+https://github.com/rust-lang/crates.io-index |
| serde_with | 3.25.0 | registry+https://github.com/rust-lang/crates.io-index |
| serde_with_macros | 3.25.0 | registry+https://github.com/rust-lang/crates.io-index |
| serialize-to-javascript | 0.1.2 | registry+https://github.com/rust-lang/crates.io-index |
| serialize-to-javascript-impl | 0.1.2 | registry+https://github.com/rust-lang/crates.io-index |
| servo_arc | 0.5.0 | registry+https://github.com/rust-lang/crates.io-index |
| sha2 | 0.11.3 | registry+https://github.com/rust-lang/crates.io-index |
| shlex | 2.0.1 | registry+https://github.com/rust-lang/crates.io-index |
| simd-adler32 | 0.3.10 | registry+https://github.com/rust-lang/crates.io-index |
| siphasher | 1.0.5 | registry+https://github.com/rust-lang/crates.io-index |
| slab | 0.4.12 | registry+https://github.com/rust-lang/crates.io-index |
| smallvec | 1.16.6 | registry+https://github.com/rust-lang/crates.io-index |
| socket2 | 0.6.7 | registry+https://github.com/rust-lang/crates.io-index |
| soup3 | 0.9.0 | registry+https://github.com/rust-lang/crates.io-index |
| soup3-sys | 0.9.0 | registry+https://github.com/rust-lang/crates.io-index |
| stable_deref_trait | 1.2.1 | registry+https://github.com/rust-lang/crates.io-index |
| static_vcruntime | 3.0.0 | registry+https://github.com/rust-lang/crates.io-index |
| string_cache | 0.11.0 | registry+https://github.com/rust-lang/crates.io-index |
| string_cache_codegen | 0.11.2 | registry+https://github.com/rust-lang/crates.io-index |
| strsim | 0.11.1 | registry+https://github.com/rust-lang/crates.io-index |
| swift-rs | 1.0.9 | registry+https://github.com/rust-lang/crates.io-index |
| syn | 2.0.119 | registry+https://github.com/rust-lang/crates.io-index |
| syn | 3.0.10 | registry+https://github.com/rust-lang/crates.io-index |
| sync_wrapper | 1.0.3 | registry+https://github.com/rust-lang/crates.io-index |
| synstructure | 0.14.0 | registry+https://github.com/rust-lang/crates.io-index |
| system-deps | 7.0.8 | registry+https://github.com/rust-lang/crates.io-index |
| system-deps | 9.0.1 | registry+https://github.com/rust-lang/crates.io-index |
| tao | 0.38.0 | registry+https://github.com/rust-lang/crates.io-index |
| tao-macros | 0.1.4 | registry+https://github.com/rust-lang/crates.io-index |
| target-lexicon | 0.13.5 | registry+https://github.com/rust-lang/crates.io-index |
| tauri | 2.13.1 | registry+https://github.com/rust-lang/crates.io-index |
| tauri-build | 2.8.1 | registry+https://github.com/rust-lang/crates.io-index |
| tauri-codegen | 2.8.1 | registry+https://github.com/rust-lang/crates.io-index |
| tauri-macros | 2.8.1 | registry+https://github.com/rust-lang/crates.io-index |
| tauri-runtime | 2.13.1 | registry+https://github.com/rust-lang/crates.io-index |
| tauri-runtime-wry | 2.14.0 | registry+https://github.com/rust-lang/crates.io-index |
| tauri-utils | 2.11.1 | registry+https://github.com/rust-lang/crates.io-index |
| tauri-winres | 0.3.7 | registry+https://github.com/rust-lang/crates.io-index |
| tendril | 0.5.1 | registry+https://github.com/rust-lang/crates.io-index |
| thiserror | 1.0.69 | registry+https://github.com/rust-lang/crates.io-index |
| thiserror | 2.0.21 | registry+https://github.com/rust-lang/crates.io-index |
| thiserror-impl | 1.0.69 | registry+https://github.com/rust-lang/crates.io-index |
| thiserror-impl | 2.0.21 | registry+https://github.com/rust-lang/crates.io-index |
| time | 0.3.55 | registry+https://github.com/rust-lang/crates.io-index |
| time-core | 0.1.9 | registry+https://github.com/rust-lang/crates.io-index |
| time-macros | 0.2.32 | registry+https://github.com/rust-lang/crates.io-index |
| tinystr | 0.8.5 | registry+https://github.com/rust-lang/crates.io-index |
| tokio | 1.54.2 | registry+https://github.com/rust-lang/crates.io-index |
| tokio-util | 0.7.20 | registry+https://github.com/rust-lang/crates.io-index |
| toml | 1.2.3+spec-1.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| toml_datetime | 1.1.3+spec-1.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| toml_edit | 0.25.21+spec-1.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| toml_parser | 1.1.7+spec-1.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| toml_writer | 1.2.0+spec-1.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| tower | 0.5.3 | registry+https://github.com/rust-lang/crates.io-index |
| tower-http | 0.6.11 | registry+https://github.com/rust-lang/crates.io-index |
| tower-layer | 0.3.3 | registry+https://github.com/rust-lang/crates.io-index |
| tower-service | 0.3.3 | registry+https://github.com/rust-lang/crates.io-index |
| tracing | 0.1.44 | registry+https://github.com/rust-lang/crates.io-index |
| tracing-core | 0.1.37 | registry+https://github.com/rust-lang/crates.io-index |
| try-lock | 0.2.5 | registry+https://github.com/rust-lang/crates.io-index |
| typeid | 1.0.3 | registry+https://github.com/rust-lang/crates.io-index |
| typenum | 1.20.1 | registry+https://github.com/rust-lang/crates.io-index |
| unicode-ident | 1.0.27 | registry+https://github.com/rust-lang/crates.io-index |
| unicode-segmentation | 1.14.0 | registry+https://github.com/rust-lang/crates.io-index |
| url | 2.5.9 | registry+https://github.com/rust-lang/crates.io-index |
| urlpattern | 0.6.0 | registry+https://github.com/rust-lang/crates.io-index |
| utf8_iter | 1.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| utf_types | 1.0.0 | registry+https://github.com/rust-lang/crates.io-index |
| uuid | 1.29.3 | registry+https://github.com/rust-lang/crates.io-index |
| version-compare | 0.2.1 | registry+https://github.com/rust-lang/crates.io-index |
| version_check | 0.9.5 | registry+https://github.com/rust-lang/crates.io-index |
| vswhom | 0.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| vswhom-sys | 0.1.3 | registry+https://github.com/rust-lang/crates.io-index |
| walkdir | 2.5.1 | registry+https://github.com/rust-lang/crates.io-index |
| want | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| wasi | 0.11.1+wasi-snapshot-preview1 | registry+https://github.com/rust-lang/crates.io-index |
| wasip2 | 1.0.4+wasi-0.2.12 | registry+https://github.com/rust-lang/crates.io-index |
| wasm-bindgen | 0.2.130 | registry+https://github.com/rust-lang/crates.io-index |
| wasm-bindgen-futures | 0.4.80 | registry+https://github.com/rust-lang/crates.io-index |
| wasm-bindgen-macro | 0.2.130 | registry+https://github.com/rust-lang/crates.io-index |
| wasm-bindgen-macro-support | 0.2.130 | registry+https://github.com/rust-lang/crates.io-index |
| wasm-bindgen-shared | 0.2.130 | registry+https://github.com/rust-lang/crates.io-index |
| wasm-streams | 0.5.0 | registry+https://github.com/rust-lang/crates.io-index |
| web-sys | 0.3.107 | registry+https://github.com/rust-lang/crates.io-index |
| web-time | 1.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| web_atoms | 0.3.0 | registry+https://github.com/rust-lang/crates.io-index |
| webkit2gtk | 3.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| webkit2gtk-sys | 3.1.0 | registry+https://github.com/rust-lang/crates.io-index |
| webview2-com | 0.39.1 | registry+https://github.com/rust-lang/crates.io-index |
| webview2-com-macros | 0.8.1 | registry+https://github.com/rust-lang/crates.io-index |
| webview2-com-sys | 0.39.1 | registry+https://github.com/rust-lang/crates.io-index |
| winapi | 0.3.9 | registry+https://github.com/rust-lang/crates.io-index |
| winapi-i686-pc-windows-gnu | 0.4.0 | registry+https://github.com/rust-lang/crates.io-index |
| winapi-util | 0.1.11 | registry+https://github.com/rust-lang/crates.io-index |
| winapi-x86_64-pc-windows-gnu | 0.4.0 | registry+https://github.com/rust-lang/crates.io-index |
| window-vibrancy | 0.8.1 | registry+https://github.com/rust-lang/crates.io-index |
| windows | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows | 0.62.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows-collections | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-collections | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows-core | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-core | 0.62.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows-future | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-future | 0.3.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows-implement | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-implement | 0.60.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows-interface | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-interface | 0.59.3 | registry+https://github.com/rust-lang/crates.io-index |
| windows-link | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-link | 0.2.1 | registry+https://github.com/rust-lang/crates.io-index |
| windows-numerics | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-numerics | 0.3.1 | registry+https://github.com/rust-lang/crates.io-index |
| windows-reference | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-result | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-result | 0.4.1 | registry+https://github.com/rust-lang/crates.io-index |
| windows-strings | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-strings | 0.5.1 | registry+https://github.com/rust-lang/crates.io-index |
| windows-sys | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-sys | 0.45.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-sys | 0.61.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows-targets | 0.42.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows-threading | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-threading | 0.2.1 | registry+https://github.com/rust-lang/crates.io-index |
| windows-time | 0.101.0 | registry+https://github.com/rust-lang/crates.io-index |
| windows-version | 0.1.7 | registry+https://github.com/rust-lang/crates.io-index |
| windows_aarch64_gnullvm | 0.42.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows_aarch64_msvc | 0.42.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows_i686_gnu | 0.42.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows_i686_msvc | 0.42.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows_x86_64_gnu | 0.42.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows_x86_64_gnullvm | 0.42.2 | registry+https://github.com/rust-lang/crates.io-index |
| windows_x86_64_msvc | 0.42.2 | registry+https://github.com/rust-lang/crates.io-index |
| winnow | 1.0.5 | registry+https://github.com/rust-lang/crates.io-index |
| winreg | 0.56.0 | registry+https://github.com/rust-lang/crates.io-index |
| wit-bindgen | 0.57.1 | registry+https://github.com/rust-lang/crates.io-index |
| writeable | 0.6.4 | registry+https://github.com/rust-lang/crates.io-index |
| wry | 0.58.2 | registry+https://github.com/rust-lang/crates.io-index |
| yoke | 0.8.4 | registry+https://github.com/rust-lang/crates.io-index |
| yoke-derive | 0.8.4 | registry+https://github.com/rust-lang/crates.io-index |
| zerofrom | 0.1.8 | registry+https://github.com/rust-lang/crates.io-index |
| zerofrom-derive | 0.1.8 | registry+https://github.com/rust-lang/crates.io-index |
| zerotrie | 0.2.5 | registry+https://github.com/rust-lang/crates.io-index |
| zerovec | 0.11.9 | registry+https://github.com/rust-lang/crates.io-index |
| zerovec-derive | 0.11.7 | registry+https://github.com/rust-lang/crates.io-index |
| zlib-rs | 0.6.9 | registry+https://github.com/rust-lang/crates.io-index |
| zmij | 1.0.23 | registry+https://github.com/rust-lang/crates.io-index |

## Inventory: ui/package-lock.json

Full per-package licenses are in [UI-LICENSES.md](UI-LICENSES.md). Note: `caniuse-lite` is licensed CC-BY-4.0; its attribution is in [../THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md).

| Package | Version |
|---|---|
| @babel/code-frame | 7.29.17 |
| @babel/compat-data | 7.29.17 |
| @babel/core | 7.29.19 |
| @babel/generator | 7.29.19 |
| @babel/helper-compilation-targets | 7.29.17 |
| @babel/helper-globals | 7.29.17 |
| @babel/helper-module-imports | 7.29.17 |
| @babel/helper-module-transforms | 7.29.17 |
| @babel/helper-plugin-utils | 7.29.17 |
| @babel/helper-string-parser | 7.29.17 |
| @babel/helper-validator-identifier | 7.29.17 |
| @babel/helper-validator-option | 7.29.17 |
| @babel/helpers | 7.29.19 |
| @babel/parser | 7.29.19 |
| @babel/plugin-transform-react-jsx-self | 7.29.7 |
| @babel/plugin-transform-react-jsx-source | 7.29.7 |
| @babel/template | 7.29.17 |
| @babel/traverse | 7.29.18 |
| @babel/types | 7.29.18 |
| @esbuild/aix-ppc64 | 0.25.12 |
| @esbuild/android-arm | 0.25.12 |
| @esbuild/android-arm64 | 0.25.12 |
| @esbuild/android-x64 | 0.25.12 |
| @esbuild/darwin-arm64 | 0.25.12 |
| @esbuild/darwin-x64 | 0.25.12 |
| @esbuild/freebsd-arm64 | 0.25.12 |
| @esbuild/freebsd-x64 | 0.25.12 |
| @esbuild/linux-arm | 0.25.12 |
| @esbuild/linux-arm64 | 0.25.12 |
| @esbuild/linux-ia32 | 0.25.12 |
| @esbuild/linux-loong64 | 0.25.12 |
| @esbuild/linux-mips64el | 0.25.12 |
| @esbuild/linux-ppc64 | 0.25.12 |
| @esbuild/linux-riscv64 | 0.25.12 |
| @esbuild/linux-s390x | 0.25.12 |
| @esbuild/linux-x64 | 0.25.12 |
| @esbuild/netbsd-arm64 | 0.25.12 |
| @esbuild/netbsd-x64 | 0.25.12 |
| @esbuild/openbsd-arm64 | 0.25.12 |
| @esbuild/openbsd-x64 | 0.25.12 |
| @esbuild/openharmony-arm64 | 0.25.12 |
| @esbuild/sunos-x64 | 0.25.12 |
| @esbuild/win32-arm64 | 0.25.12 |
| @esbuild/win32-ia32 | 0.25.12 |
| @esbuild/win32-x64 | 0.25.12 |
| @jridgewell/gen-mapping | 0.3.13 |
| @jridgewell/remapping | 2.3.5 |
| @jridgewell/resolve-uri | 3.1.3 |
| @jridgewell/sourcemap-codec | 1.6.0 |
| @jridgewell/trace-mapping | 0.3.31 |
| @rolldown/pluginutils | 1.0.0-beta.27 |
| @rollup/rollup-android-arm-eabi | 4.70.2 |
| @rollup/rollup-android-arm64 | 4.70.2 |
| @rollup/rollup-android-x64 | 4.70.2 |
| @rollup/rollup-darwin-arm64 | 4.70.2 |
| @rollup/rollup-darwin-x64 | 4.70.2 |
| @rollup/rollup-freebsd-arm64 | 4.70.2 |
| @rollup/rollup-freebsd-x64 | 4.70.2 |
| @rollup/rollup-linux-arm-gnueabihf | 4.70.2 |
| @rollup/rollup-linux-arm-musleabihf | 4.70.2 |
| @rollup/rollup-linux-arm64-gnu | 4.70.2 |
| @rollup/rollup-linux-arm64-musl | 4.70.2 |
| @rollup/rollup-linux-loong64-gnu | 4.70.2 |
| @rollup/rollup-linux-loong64-musl | 4.70.2 |
| @rollup/rollup-linux-ppc64-gnu | 4.70.2 |
| @rollup/rollup-linux-ppc64-musl | 4.70.2 |
| @rollup/rollup-linux-riscv64-gnu | 4.70.2 |
| @rollup/rollup-linux-riscv64-musl | 4.70.2 |
| @rollup/rollup-linux-s390x-gnu | 4.70.2 |
| @rollup/rollup-linux-x64-gnu | 4.70.2 |
| @rollup/rollup-linux-x64-musl | 4.70.2 |
| @rollup/rollup-openbsd-x64 | 4.70.2 |
| @rollup/rollup-openharmony-arm64 | 4.70.2 |
| @rollup/rollup-win32-arm64-msvc | 4.70.2 |
| @rollup/rollup-win32-ia32-msvc | 4.70.2 |
| @rollup/rollup-win32-x64-gnu | 4.70.2 |
| @rollup/rollup-win32-x64-msvc | 4.70.2 |
| @tauri-apps/api | 2.13.0 |
| @tauri-apps/cli | 2.13.1 |
| @tauri-apps/cli-darwin-arm64 | 2.13.1 |
| @tauri-apps/cli-darwin-x64 | 2.13.1 |
| @tauri-apps/cli-linux-arm-gnueabihf | 2.13.1 |
| @tauri-apps/cli-linux-arm64-gnu | 2.13.1 |
| @tauri-apps/cli-linux-arm64-musl | 2.13.1 |
| @tauri-apps/cli-linux-riscv64-gnu | 2.13.1 |
| @tauri-apps/cli-linux-x64-gnu | 2.13.1 |
| @tauri-apps/cli-linux-x64-musl | 2.13.1 |
| @tauri-apps/cli-win32-arm64-msvc | 2.13.1 |
| @tauri-apps/cli-win32-ia32-msvc | 2.13.1 |
| @tauri-apps/cli-win32-x64-msvc | 2.13.1 |
| @types/babel__core | 7.20.5 |
| @types/babel__generator | 7.27.1 |
| @types/babel__template | 7.4.4 |
| @types/babel__traverse | 7.28.0 |
| @types/estree | 1.0.11 |
| @types/react | 19.3.3 |
| @types/react-dom | 19.3.0 |
| @vitejs/plugin-react | 4.7.0 |
| baseline-browser-mapping | 2.11.44 |
| browserslist | 4.29.6 |
| caniuse-lite | 1.0.30001833 |
| convert-source-map | 2.0.0 |
| csstype | 3.2.4 |
| debug | 4.4.3 |
| electron-to-chromium | 1.5.506 |
| esbuild | 0.25.12 |
| escalade | 3.2.0 |
| fdir | 6.5.0 |
| fsevents | 2.3.3 |
| gensync | 1.0.0-beta.2 |
| js-tokens | 4.0.0 |
| jsesc | 3.1.0 |
| json5 | 2.2.3 |
| lru-cache | 5.1.1 |
| ms | 2.1.3 |
| nanoid | 3.3.20 |
| node-releases | 2.0.69 |
| picocolors | 1.1.1 |
| picomatch | 4.0.7 |
| postcss | 8.5.35 |
| react | 19.3.1 |
| react-dom | 19.3.1 |
| react-refresh | 0.17.0 |
| rollup | 4.70.2 |
| scheduler | 0.28.0 |
| semver | 6.3.2 |
| source-map-js | 1.3.0 |
| tinyglobby | 0.2.17 |
| typescript | 5.9.3 |
| update-browserslist-db | 1.4.0 |
| vite | 6.4.6 |
| yallist | 3.1.1 |

Counts: root Cargo.lock 20 packages; src-tauri Cargo.lock 378 package entries (356 unique names); npm 132 packages.
