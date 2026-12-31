# Attribution & data provenance

GXboard is a local Rust workbench. Its feature comparison uses the installed
**Xboard 2.3.2** application (`D:\app\Xboard\x-board.exe`,
56,335,360 bytes, SHA-256 `3e54e9397a714401ba53dffdb6d203a11e458f5f06177569efbaa303c05e8735`).

## Artefacts reused in the GPUI project

- **Voice studio** (`packages/voice-studio`) adapts the user's local 声笺 audio
  controls, Python engines and Node client. The workbench uses its own lightning
  mark. The recording robot and film clapperboard are original illustrations
  created for this workspace. The Lin and Yuan preset recordings come from
  the local Drawcast presets, the four voice vectors from kokoro-js 1.2.1, and the
  tokenizer from onnx-community/Kokoro-82M-v1.0-ONNX. Personal takes, API keys,
  TTS weights and runtime libraries are excluded. See the
  [runtime and model sources](../packages/voice-studio/README.md#依赖与来源).

- **Douyin** (`assets/studio/douyin.png`) uses the
  [original icon](https://lf-douyin-pc-web.douyinstatic.com/obj/douyin-pc-web/2025_0313_logo.png)
  linked by the [Douyin website](https://www.douyin.com/help) to identify the platform.
  The player, robot, camera and travel graphics are original SVG illustrations.
  [douyin-mcp](https://github.com/yunsur/douyin-mcp) informed the request and response
  formats for the native Rust client. It is not a runtime dependency.

- **Browser marks** (`assets/bookmarks/*.png`) identify bookmark sources.
  Google Chrome and Microsoft Edge stable and Beta use the original
  `VisualElements/SmallLogo{,Beta}.png` from their Windows distributions.
  [Brave](https://github.com/brave/brave-core/blob/master/app/theme/brave/product_logo_64.png)
  and [Chromium](https://github.com/chromium/chromium/blob/main/chrome/app/theme/chromium/product_logo_64.png)
  use the 64 px product logos from the respective upstream repositories.

- **Software catalog data** (`assets/catalog.json`): normalized from the
  `xb-soft-modules-v1` runtime value produced by the original application's
  read-only `list_software_catalog`/state path. It contains 39 entries and
  their version lists, descriptions, websites, ports and captured initial
  installation state.
- **Brand icons** (`assets/brand-icons/*.svg`) and foreground/background colors
  (`assets/brand-meta.json`): the SVG literals recovered from the original
  `SoftwareView` front-end chunk and the live DOM.
- **UI icons** (`assets/ui/*.svg`): the original Ionicons-style outline icons
  rendered by the live Xboard page (or extracted from its icon chunks).
- Version 0.4 compared its spacing and color values with the installed application's light theme.

The Xboard name, logo, brand marks and original software are the property of
their respective authors. The extracted icons/data are included here only to
reproduce the installed application for the user's local interoperability
project; no redistribution or endorsement is implied. If this project is
shared publicly, replace or license these marks with the rightsholder's
permission.

## Rust dependencies

- [GPUI 0.3.0](https://crates.io/crates/gpui) (Apache-2.0) and
  `gpui_platform` 0.3.0 from the Zed project.
- `serde` / `serde_json` (MIT/Apache-2.0).

See `Cargo.lock` for the complete transitive dependency versions and their
individual licenses.


## GXboard rename

The local project was renamed **GXboard** at the user's request. References to
**Xboard** in this document identify the original application used as the
analysis target and source of the recreated data; they are not a claim that
GXboard is an official Xboard release.

## Additional Rust dependencies

- `rusqlite` 0.44 (MIT) with bundled SQLite for the Database workspace.
- `base64` 0.23, `percent-encoding` 2, `sha2` 0.11, `uuid` 1, `chrono` 0.4 and
  `regex` 1 for the local toolbox tools.
- Network commands and SSH use the Windows-provided `curl.exe` and `ssh.exe`
  executables at runtime and are not redistributed in this repository.


## GXboard 0.4.0

- [GPUI Kit](https://gpui-kit.com/zh-CN/component/) supplies the component library
  and bundled assets through `gpui-component` and `gpui-kit-assets` 1.0.0.
  The application initializes the component root and uses the library for
  inputs, editors, buttons, switches, selection controls and menus.
- `assets/database/*.svg` and `assets/ui/` contain local copies or adaptations of
  the engine marks and interface artwork used for the Xboard comparison.
  `assets/ai-tools.json` preserves the local Xboard catalog, including repeated
  links across categories. The referenced services own their respective marks.
- `docs/screenshots/0.4/` contains pairs of window captures made locally for
  visual comparison. The filenames identify the product and view. Rights to
  the original application, screenshots, artwork and catalog remain with their
  respective owners. Check permissions separately before redistributing these
  resources or binaries containing them.

## GXboard 0.5.0

- The folded G, mountain scene, connection illustration and four launcher
  illustrations in `assets/studio/` were drawn for GXboard. The Windows icon
  is rasterized from `glyph.svg` by `build.rs` with `resvg` and embedded with
  `embed-resource`. The new workspace and theme are in `src/app/studio.rs`
  and `src/theme.rs`.
- The desktop UI uses [GPUI Kit](https://gpui-kit.com/zh-CN/component/).
  [AI for UI](https://aiforui.dev/skills) provided the design review and
  motion planning methods documented in [DESIGN.md](DESIGN.md).
- Terminal sessions use `portable-pty` and `vt100`. The 0.5 screenshots are
  local app captures from isolated development and release runs. Remaining
  catalog and third-party icon sources are listed above.

## GXboard 0.6.0

- The native app embeds the X mark, robot, launch illustrations and empty states from the approved local `GXboard.html` prototype. Adapted SVGs live in `assets/studio/`. The embedded Windows icon uses the current `glyph.svg`.
- The interface uses GPUI, GPUI Component, GPUI Kit assets, portable-pty, vt100, and sqlformat. See `Cargo.lock` for the exact dependency versions.

## GXboard 0.7.0

- JavaScript is evaluated with [QuickJS-NG](https://github.com/quickjs-ng/quickjs) via [rquickjs](https://github.com/DelSkayn/rquickjs). The desktop editor uses [tree-sitter-javascript](https://github.com/tree-sitter/tree-sitter-javascript). The scripting helpers in GXboard are implemented locally.
- The account service uses tiny_http, SQLite via rusqlite, and RustCrypto PBKDF2 and SHA-256. Cargo.lock records the versions. Stripe Checkout is optional and is contacted only by a configured account server at the user's request.
- The SSH fixture uses [AsyncSSH](https://asyncssh.readthedocs.io/) for development tests only. External OpenSSH, database servers and Python test tools are not part of the desktop download.

## GXboard 0.8.0

- [Quiet.md](https://github.com/s1dashu/quiet-md) by s1dashu (MIT) supplies the document model, rich text editor, layout and GPUI extensions. The local package includes the [embeddable editor port](https://github.com/icai/quiet-md-editor) by icai (MIT). GXboard integrates the editor and reader, uses its own app identity and stores its notes separately. Source revisions and changes are recorded in [the package notes](../packages/quiet-md/README.md).
- GPUI 0.3.0 from Zed (Apache-2.0) is included as a modified path dependency. The app and editor share GPUI Kit assets. Formula fonts are from [KaTeX](https://github.com/KaTeX/KaTeX) (MIT). Icons use [Lucide](https://lucide.dev/) through the GPUI Kit assets package.
- The distribution includes THIRD-PARTY-0.8.txt with the editor, font, icon and framework notices.

## GXboard 0.8.1

- Qingye Devices (`qingye-cast`) uses [qrcode](https://github.com/kennytm/qrcode-rust), [Rustls](https://github.com/rustls/rustls), [rcgen](https://github.com/rustls/rcgen), [ring](https://github.com/briansmith/ring) and the [SRTP implementation from webrtc-rs](https://github.com/webrtc-rs/webrtc) on Windows. Exact Rust dependencies are recorded in Cargo.lock.
- The Android app uses [ZXing Core](https://github.com/zxing/zxing) 3.5.4 (Apache-2.0) and [Cisco libSRTP](https://github.com/cisco/libsrtp) 2.7.0 (BSD-3-Clause). Their [license notices](../packages/qingye-cast/android/src/main/assets/THIRD-PARTY.txt) ship in the APK.

The project includes a modified copy of [GPUI Component 1.0.0](https://github.com/longbridge/gpui-kit/tree/9c586e3a6ee147841a75aed97a33dcc8f47a870f/crates/component) in `packages/gpui-component` under Apache-2.0. The menu module adapts dropdown positioning, popup surfaces, row highlights and transitions for GXboard. The package manifest omits upstream integration and benchmark targets. The Quiet.md editor package also adapts its menu styles and transitions. The component library, editor and application use the bundled Lucide icons.
