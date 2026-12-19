# REA analysis of Xboard 2.3.2

See the [0.4.0 comparison and evidence record](REA-0.4.md) for the latest checks.

This note records the shipped-artifact and runtime evidence used to build the
GPUI recreation. Static text or CSS alone is labelled as such; runtime values
were read from the running application and are not presented as static facts.

## Target and toolchain

| Item | Value |
| --- | --- |
| Installed app | `D:\app\Xboard\x-board.exe` |
| Version | 2.3.2 |
| Bytes | 56,335,360 |
| SHA-256 | `3e54e9397a714401ba53dffdb6d203a11e458f5f06177569efbaa303c05e8735` |
| REA CLI | `rea-agents@6.4.0`, launched from the npx cache with Node 24 |
| UI framework of original | Tauri 2.x + WebView2 (native PE with embedded Tauri assets) |

The original exe was restored after the runtime analysis and re-hashed to the
value above. A temporary analysis copy with a changed WebView2 debugging
argument was used only to obtain a loopback CDP endpoint; it was removed from
the installed location after capturing evidence.

## REA steps and Evidence

| Step | REA CLI operation | Evidence ID | What it gave us |
| --- | --- | --- | --- |
| 1 | `inspect-artifact` | `ev_e37be97acad9564bcfe14fd55d08e6dcc62a750596a011639154cc936cfb344e` | PE32+ root identity, size, section inventory; confirms a single native Rust binary rather than an archive |
| 2 | `list-browser-targets` | `ev_8c6287e99dda8e748079671dcbe96c3e81295f61ead072b329266f14d5828cc1` | One Xboard page target at `http://tauri.localhost/#/` |
| 3 | `inspect-web-page` | `ev_c8ac0eb7840f540fc4b260b5c6610cd04b717d92e0ac91850bb4f6b89be5f7e3` | Home page DOM (439 nodes), accessibility tree, 36 loaded scripts, 39 resources, storage key names |
| 4 | `capture-web-screenshot` | `ev_31de971a8219127a75658b216417072a73ef9884b9d5a390bdf871272936715e` | 1280×800 home viewport screenshot |
| 5 | `inspect-web-page` after clicking 软件服务 | `ev_05a730e73c75803d158b8fa0b835ea1d3ac62d327b4e4d3386a03d9d7c0fa905` | Software page DOM/accessibility state: 39 software cards, category tabs, status counts |
| 6 | `capture-web-screenshot` | `ev_a381db81152dfdcf3dea23481b0646c8d2546587db12e0cb6fe193bc2d78687e` | Exact 1280×800 software page screenshot used as the visual reference |
| 7 | `analyze-web-bundle` | `ev_42c7eda2f4d8f1615c65770646044ecb8886dd2c0b93abb2bfa6ec79eea8cf84` | Static JavaScript bundle analysis (5 observations, 3 inferences, 1 unknown) |

`docs/rea/` contains: the original artifact inspection record, the browser
target list, a summary of the software page inspection, and a summary of the
web-bundle analysis. Raw timestamps and full DOM dumps are not copied into the
project; the Evidence IDs above identify them in the original REA ledger.

Supporting REA use during the investigation:

- `rea inspect-pe-resources` on the analysis copy confirmed PE resources were
  present in the executable and gave icon-group metadata (the copy's SHA-256
  is different from the installed-file hash above, so its Evidence is not
  cited as the original artifact identity).
- `rea doctor` reported no configured Ghidra/IDA provider on this host.
  Native disassembly was therefore not claimed; the reconstruction relies on
  shipped assets, runtime WebView evidence, and read-only state introspection.

## How the frontend and data were recovered

1. The PE's readable strings contain the Tauri asset map keys
   (`/assets/index-BqaHvTSU.js`, 379 `/assets/*` chunks, 9 database icons,
   `/favicon.svg`) and the WebView user-data/cache path. The application
   announces `tauri-2.11.2` in diagnostic strings.
2. The original is a Tauri app using `tauri::generate_context!()`; its PHF
   asset map stores each asset as a compressed byte slice. Reading the
   corresponding 32-byte `(str ptr, len, bytes ptr, len)` entries from
   `.rdata` and Brotli-decompressing them yielded 389 real embedded assets
   (379 JS/CSS/font chunks plus icons). This extraction was performed with a
   local parser; the Tauri source in the user's cargo registry was consulted
   for the on-disk embedding format. This is supporting evidence rather than
   an REA-native claim.
3. A temporary analysis copy of the app was started with WebView2 CDP enabled
   for this session. `list-browser-targets`, `inspect-web-page`,
   `capture-web-screenshot`, and `analyze-web-bundle` then covered the real,
   running UI. `inspect-web-page` reported the initial home page in a
   1280×800 viewport; clicking the 软件服务 menu item produced the reference
   screenshot and the 39-card DOM.
4. A read-only `Runtime.evaluate` call retrieved the value the original UI
   itself had stored in `localStorage["xb-soft-modules-v1"]` (174,672 chars).
   This was normalized into `assets/catalog.json`: 39 items with
   id/name/category/description/website/versions/initial installed flags.
   The captured state has 9 installed items and 0 running items.
5. Computed CSS from the live software page supplied the tokens in
   `src/theme.rs` and the layout numbers in `src/app.rs`:
   - header 56px; page tabs 44px; card-colour background `#fafafa`;
   - cards: 14px radius, `rgba(0,0,0,.08)` border, padding 14/16/10–12px,
     42px brand icons, 15px/650 card title, 12px/1.45 description;
   - light theme tokens: `#111111` primary, `#525252` secondary,
     `#a3a3a3` muted, `#fafafa` inset surface;
   - 39 brand icons and their per-brand foreground/background colours.

## Layout and fidelity checks

The original 1280×800 WebView screenshot was compared against a crop of the
GPUI window's 1280×800 viewport (custom 32px titlebar excluded). After tuning
the card bottom padding (GPUI text metrics ran ≈2px taller than Chromium) and
using the CSS shadow values (`0 2px 4px rgba(0,0,0,.016)`), the mean absolute
per-channel pixel difference was **8.96 / 255** in a direct alignment. The
first two row boundaries line up exactly (330→345 in content coordinates);
later row borders are within 1px (GPUI 484→499→638→653 versus the original
483→498→637→652). Remaining differences are mostly glyph rasterization and
the original screenshot hint text (the original rotates footer hints; the
GPUI version uses the hint shown in the user's screenshot).

Reference screenshot: `docs/screenshots/reference-xboard-software.png`.
GPUI screenshot: `docs/screenshots/gxboard-software.png` (GXboard 0.3.0).

## What is reconstructed vs. unknown

**Observed in the shipped app / runtime**

- 39 software entries, names, categories, descriptions, websites and version
  lists.
- Initial state: 9 installed, 0 running; the categories and status counts.
- Light-theme tokens, 4-column card layout at 1280px, drawer width 680px,
  drawer tab labels and version table columns.
- Original page structure for Home, Database, Ops, Test, Tools, and Settings
  empty states and their visible labels.

**Inferred / reimplemented for the GPUI app**

- The behavior behind "一键安装" and service start/stop is reproduced as a
  local state machine. It is persisted, but no package download or service
  process launch is performed yet.
- The original Rust command implementation is not decompiled; exact
  downloader, extraction, config and process life-cycle details are unknown.
- GXboard 0.2.0 adds real local capabilities documented in
  `docs/FUNCTIONALITY.md`: SQLite queries, curl.exe-backed API requests and
  uptime checks, ssh.exe-backed remote commands, local toolbox utilities and
  notes. Real AI replies, SFTP, site/SSL/tunnel workflows, capture debugging
  and non-SQLite query drivers are still outside this recreation.
- Animations, focus rings and exact native window decorations differ slightly
  from the WebView-based original. The 32px caption is drawn in GPUI so the
  layout matches the light reference independent of the Windows theme.

## Reproduction commands used (representative)

```powershell
$rea = 'C:\Users\Administrator\AppData\Local\npm-cache\_npx\9b9809298fe40d2c\node_modules\rea-agents\scripts\rea.mjs'
node $rea inspect-artifact 'D:\app\Xboard\x-board.exe' --format json
node $rea list-browser-targets 'http://127.0.0.1:9222'
node $rea inspect-web-page 'http://127.0.0.1:9222' <targetId> --allowed-origins 'http://tauri.localhost' --include-accessibility-text --include-storage-keys
node $rea capture-web-screenshot 'http://127.0.0.1:9222' <targetId> --allowed-origins 'http://tauri.localhost' --format json
node $rea analyze-web-bundle 'http://127.0.0.1:9222' <targetId> --allowed-origins 'http://tauri.localhost'
```

The exact target ID, page URL, evidence offsets and content hashes are in
`docs/rea/`. The original application was not modified permanently.


## GXboard 0.3.0 REA port update

The extracted front-end (`D:\deepseek_home\xboard-rea\extracted_frontend`) remains
the specification used for data and command contracts:

- The 39 software entries and all version URLs came from the original software
  catalogue. `soft_list_all`, `soft_install`, `soft_start`, `soft_stop`,
  `soft_uninstall`, `soft_use_version` and related command shapes were read from
  the original `index-BqaHvTSU.js` wrapper block.
- `ToolboxView-DIecm8VP.js` contains a `J=[...]` AI tool array. Its 18 categories
  / 481 raw cards (459 unique URLs after rechecking the bundled file) were extracted verbatim into
  `assets/ai-tools.json`; the old "cloud not connected" notice is gone.
- Database, Redis, FtpView/FtpPanel, ApiView, Mitm, SettingsView and tray labels
  and command names in the Rust implementation were cross-checked against the
  corresponding original chunks. Remaining differences are documented in
  `docs/FUNCTIONALITY.md`.
