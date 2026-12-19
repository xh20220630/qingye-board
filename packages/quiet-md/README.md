# Quiet.md editor in GXboard

The desktop app depends on this local Rust library as `quiet-md-editor`. Build from the GXboard root with `cargo build --release --locked`. The host, GPUI Kit and the editor must share one GPUI runtime. The root Cargo manifest supplies that override.

## Source revisions

- [Quiet.md v0.1.9](https://github.com/s1dashu/quiet-md/tree/db8d17204879415b410d11790d075d558b58659b) supplies matching original document, language, palette, emoji, editor and reading modules and the `all-blocks.xml` fixture. The MIT license is included.
- [icai/quiet-md-editor at b47fc4d](https://github.com/icai/quiet-md-editor/tree/b47fc4df4fd4b2796b44bb71031e2b12f4d5ba52) forms the library layout and embed adapter. Its embedded copy of the Quiet.md core lives in `src/fdl_core`. The upstream [porting notes](PORTING.md) describe the original port and contain paths specific to that host.
- [Quiet.md at 89ef3b8](https://github.com/s1dashu/quiet-md/tree/89ef3b85922b5193c27cc48066a042caa0280d33/vendor/gpui/patches) supplies the behavior of patches 0005 (column widths), 0006 (row drawing), 0007 (list metrics), 0013 (hollow images) and 0014 (visible image loading). The relevant changes are applied to GPUI 0.3.0 under `../gpui` with its Apache license.
- KaTeX fonts and their MIT notice are under `assets/fonts/katex`. Icons are provided by the host through GPUI Kit. No Quiet.md product branding or commercial icon sets are required.

## GXboard changes

The Windows build adapts GPUI element conversion, shadows, scrolling and key bindings to GPUI 0.3.0. The desktop host supplies asset lookup, language, theme, and the data directory. The library build embeds editor themes and formula assets. It omits the standalone application's window, updater and library-management services.

`src/embed.rs` exposes the editor and its read-only view. `decode_note` restores a rich document when available and otherwise parses Markdown. `encode_note` emits both Quiet XML and Markdown while preserving front matter and keeping the host title separate. The host drops the previous XML after a source edit. The reader also protects its document from edit events. Attachment lookup is limited to the host's asset directories.

The notebook controller is in `../../src/app/notebook.rs`. GXboard owns saving, drafts, WebDAV and account synchronization. The two apps use separate data directories. The editor does not launch a separate process.

## Verification

Run from the repository root.

```powershell
cargo test --locked -p quiet-md-editor --lib
cargo test --locked -p gxboard
```

When updating the package, recheck the editor patches against the current GPUI dependency, test Markdown and XML round trips, and exercise Windows input, save, read-only rendering and the split preview in the native window.
