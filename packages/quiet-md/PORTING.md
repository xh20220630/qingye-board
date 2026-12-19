# quiet-md-editor（移植说明）

上游：[Quiet.md](https://github.com/s1dashu/quiet-md) 最新源码（`crates/core` 0.1.11）的 `src/`（MIT）。
本地参考副本：`/Users/terry/nuecms-workspace/quiet-md-main`。

> 当前状态（2026-12-01）：`fdl_core` 已内联到 `src/fdl_core/`，不再作为独立 crate
> 依赖；上游源码里与编辑器 UI 同名的 `editor` 模块改名为 `fdl_editor`（5 处
> `crate::editor` 引用同步改写），其余 `crate::model` 等路径通过 crate 根
> re-export 解析。GPUI 依赖改用 crates.io 上的 `gpui-pre-ext`（同一份 fork 的
> 新包名）；宿主 workspace 用 `vendor/gpui-pre-ext` 的 shim 保证它与 gpui-kit
> 仍指向同一份 `vendor/gpui-pre`，避免两套 GUI 运行时。

## 定位

只保留 **quiet-md 的编辑/渲染层**，宿主外壳全部剪掉，结构对齐
`crates/gpui-notion`（一个只做文档编辑的 crate，由宿主窗口嵌入）。

## 保留的模块（47 个 rs 文件，约 3.0 万行）

| 模块 | 作用 |
|---|---|
| `editor/`（30 个文件） | 块模型、排版、交互、块类型（表格/图片/公式/倒计时/文件/提醒/网格/封面…） |
| `editor_theme` / `themes` / `theme` / `feishu_theme` | 排版与配色 token（quiet-md 的观感来源） |
| `editor_ui` / `ui` | 菜单、浮层、提示条、图标（见下） |
| `settings` | 语言枚举 + 文案入口 + 偏好读写（`Lang` / `text` / `label` / `prefs`） |
| `i18n`（+ `i18n/<locale>.json`，25 种语言） | 运行期语言包（点号键 `editor.*`）；查找顺序与打包落点见下 |
| `shortcuts` | 按键提示与绑定重建（`hint` / `pc_binding`） |
| `input` / `highlight` / `clipboard` / `assets` | 输入法文本域、代码高亮、剪贴板、封面/公式字体资源 |
| `editor/stats.rs` | 选区字数统计（从上游 `docinfo` 内联） |
| `lib.rs` | 模块清单 + `devtools` 空实现 |

## 图标：全部换成 gpui-kit 内置 Lucide

- 上游自带 `assets/editor-icons`（173 个 SVG）与 `assets/icons`（70 个）；
  **两者都已删除**，改走 `gpui-kit-assets` 的 `icons/*.svg`，与 `gpui-notion`
  的 `Lucide` 完全同一条路。
- `ui::icon` 里有一张 quiet-md 名 → Lucide 名的映射表（`bin → trash`、
  `doc-blue → file-text`、`merge-cells → table-cells-merge`、`reminder → bell` …），
  其余同名直接透传。
- 散落在 `editor/*` 的 23 处硬编码路径统一走 `editor_ui::icon_path(name)`。
  文件类型图标从「page + fold + 白字」三层合成简化为单个 Lucide 文件图标。
- **前提**：宿主注册的 `AssetSource` 必须能提供 `icons/*.svg`。Reminder 主程序
  已经通过 gpui-kit 提供（gpui-notion 就在用），嵌入时不用额外处理；单独跑本
  crate 的 demo 则需要自己注册 gpui-kit assets。
- `assets/` 因此从 6.1M 瘦到 1.5M，只剩 `covers/`（封面库）与 `fonts/katex`
  （公式字体）。

## 剪掉的模块（宿主外壳）

`app`、`home`、`home_text`、`home_scrollbar`、`home_preview_style`、`home_folder`、
`sidebar`、`sidebar_drag`、`tree`、`trash`、`search`、`docmenu`、`quick_note`、
`onboarding`、`folders`、`local_files`、`file_history`、`big_alloc`、`modes`、
`shared_store`、`update`、`changelog`、`printing`、`native_header`（含 fallback）、
`guides`、`logging`、`html`、`docinfo`、`transfer`、`devtools.rs`。

剪枝依据是引用关系：编辑器对它们的直接引用只有 3 处，已就地内联：

| 原引用 | 处理 |
|---|---|
| `crate::transfer::radio`（倒计时标题） | 内联为 `editor/countdown.rs` 的 `fn radio` |
| `crate::docinfo::{word_count, blocks_word_count}`（选区字数） | 新建 `editor/stats.rs` |
| `crate::native_header::supported()`（窗口材质） | `theme.rs` 改为 `false`（宿主决定材质） |

另外删掉了 `ui.rs` 里三个宿主标题栏函数（`header_right_inset` /
`window_controls` / `header_icon`）。

## 与上游的差异（可审计）

有改动的文件：`lib.rs`（新增）、`settings.rs` / `shortcuts.rs` / `ui.rs`
（剪枝切片 + 图标映射）、`theme.rs`（native_header）、`editor/countdown.rs`
（radio）、`editor/render.rs`（stats 路径）、`editor/file.rs`（单层图标）、
`editor/table.rs`（图标路径类型）、`editor/text.rs`（图标路径）、
`editor_ui.rs`（`icon_path`）、`editor/stats.rs`（新增）。其余与上游逐字节相同。

依赖保持极简：`gpui`（= gpui-pre 0.3.12）、`fdl_core`、serde/uuid/image/
katex-rs/regex/base64 等；删掉了 quick-xml、raw-window-handle、html5ever、
markup5ever_rcdom、minisign-verify、core-graphics、core-foundation。

关键兼容点只有一个：

```toml
gpui = { package = "gpui-pre", version = "=0.3.12" }
```

上游 `use gpui::…` 一行未改；与宿主 `gpui-kit 0.9.1` 共用同一份 GPUI 运行时。

## gpui-pre：vendor + 9 个扩展

quiet-md 上游把 gpui 自身 vendor 在 `vendor/gpui`（基于 gpui 0.2.2），并给文本栈
加了几个方法。0.3.12 的公开 API 已经覆盖了大部分（`ShapedLineCursor`、
`ShapedLine::width`、`paint_with_underline_handler`、`paint_drop_shadows` 等都在），
缺的只有下面 9 组。做法：把 crates.io 的 `gpui-pre 0.3.12` 原样放进
`vendor/gpui-pre`（保留 `build.rs` / `resources`，去掉 examples/benches/tests），
只补这些扩展，然后用 `[patch.crates-io]` 接管：

```toml
[patch.crates-io]
gpui-pre = { path = "../../vendor/gpui-pre" }
```

| # | 扩展 | 文件 | 说明 |
|---|---|---|---|
| 1 | `RenderImage::{hollow, is_hollow, with_scale_factor}` + `hollow` 字段 | `src/assets.rs` | 像素入图集后可丢掉，只留 id/尺寸；`size/delay/frame_count` 对 hollow 图特殊处理 |
| 2 | `ImageCache::peek` / `AnyImageCache::peek` | `src/elements/image_cache.rs` | 只查缓存、不启动解码（默认 `None`） |
| 3 | `Img::load_visible_only` | `src/elements/img.rs` | 显式宽高的图片排版只查缓存，绘制时跳过裁切区外的；`get_data` 走 `peek` |
| 4 | `Window::missing_images` + `take_missing_images` | `src/window.rs` | 记录本窗口图集里画不出来的 hollow 图 |
| 5 | `Window::paint_image` 容忍 hollow | `src/window.rs` | 图集里没有像素时不 panic，记进 missing 并多要一帧 |
| 6 | `Window::paint_shadows` | `src/window.rs` | 就是 `paint_drop_shadows` 的别名（上游 fork 的名字） |
| 7 | `WrappedLine::{paint_rows, paint_background_rows}` | `src/text_system/line.rs` | 行高不一致时按 `row_tops` 画；`paint_line` / `paint_line_background` / `line_paint_bounds` 都加了 `row_tops` 与 `row_step` |
| 8 | `Styled::grid_col_widths` + `Style::grid_col_widths` | `src/styled.rs` / `src/style.rs` / `src/taffy.rs` | 显式像素列宽，映射成 taffy 的逐个 `Single(length)` |
| 9 | `ListState::{estimated_scroll_metrics, scroll_to_estimated_offset}` + `StateInner::average_item_height` | `src/elements/list.rs` | 滚动条指标：未实测条目按已实测平均高估算 |

其余差异都在本 crate 侧就地修（不改 vendor）：

| API 漂移 | 处理 |
|---|---|
| `ShapedLine::paint` 多了 `align` / `align_width` | 加 `TextAlign::default(), None`（text.rs / math.rs / ui.rs） |
| `Window::paint_svg` 多了 `data: Option<&[u8]>` 且在其前 | 参数顺序改为 `(bounds, path, None, matrix, color, cx)` |
| `Point` 不再有 `.width` / `.height` | 用 `.x` / `.y`（scrollbar / render） |
| `BoxShadow` 新增 `inset` | 补 `inset: false`（theme / feishu_theme / image） |
| `PathPromptOptions` 去掉 `extensions` | 删字段（view.rs） |
| `track_scroll` 改为收 `&UniformListScrollHandle` | 传 `&self.cat_scroll`（catalogue） |
| `Window::focus` 需要 `cx` | `Editor::focus(&self, window, cx)` |
| `KeyBinding::load` 末参是 `&App`；`Keystroke::parse` 只收 `'static` | 传 `cx`；运行期字符串走 `parse_with_os(stroke, os())` |
| `TextOverflow` / `ImageFormat` 新增变体 | 补 `_` 分支（ui.rs / image.rs） |
| `Pixels` 之间不再有 `*` | 折成 `f32` 再乘（scrollbar） |

## 语言包（`src/i18n/`）

上游把 ja/ko/es 三份表写在 `src/l10n/{es,ja,ko}.rs`（每份 700 多行 Rust 数组）。
现在改成**运行期 JSON + 点号键**，与 gpui-notion 的 `editor.*` 同一套做法，语言包
可以脱离二进制独立维护：

- 文件：`src/i18n/<locale>.json`，**locale 集合与主程序 `i18n/` 完全一致**（25 份：
  `da / de-CH / de / el / en / es / fi / fr / hi / hu / id / it / ja / ko / ms /
  nl / no / pt / ru / th / tr / uk / vi / zh-CN / zh-TW`）。键形如
  `editor.update.check`，值是该语言的文案；`zh-CN.json` 同时是「键 → 中文原文」
  字典。25 份语言包**全部是真实翻译**（无英文底稿占位），`zh-TW.json` 是按繁体
  台湾用词写的（文件 / 程式碼 / 影片 / 搜尋 等），不是简体拷贝；
- **不编进二进制**：没有 `include_str!`；语言包缺失时界面回落原文（中文），
  `en.json` 也缺时英文界面退回中文，不会 panic；
- 查找顺序：`QUIET_MD_I18N_DIR` → `<.app>/Contents/Resources/i18n/editor`
  → 仓库 `src/i18n/`；
- 源码两种写法都支持：`crate::settings::text("editor.update.check")`，或继续给
  中文原文（运行时用 `zh-CN.json` 反查出键）。后者留给数据驱动的文案 —— 块类型名、
  单位、按钮预设来自 `fdl_core` 的模型，改不成字面量键；
- 转换范围：222 处 `text("中文")` 与 14 处 `tr("中文","English")` 改成了键；
  `localized_format!("中文模板", "English", …)` 的模板字面量保留（它依赖 `format!`
  的隐式变量捕获，运行期模板替不了），但模板也进了 JSON，别的语言照样能回填；
- 剪枝：旧表 733 条里，只保留「键仍出现在源码里」或「中文原文（诊断模板取第一个
  字面量前缀）仍出现在源码 / `vendor/fdl_core` 里」的条目，最终 **312 条 × 25 种
  语言**；已删宿主外壳（关于/退出/隐藏菜单等）的 400 多条全部移除；
- 打包落点：`scripts/bundle.sh`、`packaging/macos/build-rust.sh`（Xcode 路线）、
  `scripts/watch-dev.sh` 都会把 `src/i18n/*.json` 拷到
  `Contents/Resources/i18n/editor/`；
- 为什么是二级目录：主 i18n 的文件名也是 `<locale>.json`（键是 `nav.today`
  这种点号键），放同一层会互相覆盖；二级目录两边各自升级、互不影响；
- 读进来的字符串一次性 `Box::leak` 成 `'static`（每语言几百条，有界），
  这样 `settings::text` / `label` 的 `&str` 签名一行不用改。

### gpui-notion 的语言包

同一个思路：从根 `i18n/*.json` 抽出 `editor.*`（121 条 × 25 种语言）放进
`crates/gpui-notion/i18n/<locale>.json`，由 `gpui_notion::editor::i18n::install`
自己加载（`GPUI_NOTION_I18N_DIR` → `Resources/i18n/gpui-notion` → crate 目录），
读不到就回落到内置英文。宿主不再往里塞 translator；根 `i18n/` 里的 `editor.*`
暂时保留一份做对照，确认没有漏项后可以删。

## 引擎（fdl_core）

`vendor/fdl_core` 已同步到上游 `crates/core` **0.1.11**（新增
`data_images` / `file_history` / `folders` / `layout` / `migrate`，
`Store::internal_dir()` 等）。这会影响 `crates/reminder-md` 的桥接层，
编译轮里一并处理。

## 构建

已并入根 workspace：`cargo check -p quiet-md-editor`。gpui-pre 的补丁在根
`Cargo.toml` 的 `[patch.crates-io]`，所以宿主 gpui-kit 与本 crate 链接的是
**同一份** gpui-pre（同一个窗口/文本系统运行时）；crate 自己不要再写
`[patch.crates-io]`（会报 "patch … was not used"）。

## 嵌入（`src/embed.rs`）

宿主只做两件事：

```rust
// 启动时一次：库根目录放进宿主自己的应用数据目录，再对齐界面语言。
quiet_md_editor::embed::init(quiet_md_editor::embed::library_root(data_dir));
quiet_md_editor::embed::set_language(&locale);

// 用的时候：把 Markdown 包成实体，塞进容器。
let view = cx.new(|cx| {
    EditorView::from_markdown(markdown, title, modified, PageWidth::Standard, window, cx)
});
```

- `init` 走 `Store::pin_root_dir`：**不写**独立 Quiet.md 应用的
  `library.json`（那是它自己的库位置），偏好与附件落在宿主目录下；
- `from_markdown` / `from_document` / `open(id)` 三种入口；
- `EditorView` 实现了 `Render` + `Focusable`，转发 `EditorEvent::Changed`
  为自己的 `EditorViewEvent::Changed`，宿主据此标脏；
- `set_read_only(true)` 进阅读模式，用于排版验收；
- 明暗在 `from_document` 里按 `window.appearance()` 同步。

Reminder 侧的接线在 `crates/reminder-app/src/app.rs::AppState::ensure_installed`
（打开数据库之后、创建任何窗口之前）。

## 下一轮（按顺序）

1. **编译轮（已完成）**：API 漂移（`gpui 0.2.2 → gpui-pre 0.3.12`）按模块归并，
   41 → 20 → 0 error；剩余警告（deprecated `on_scroll_wheel`、`cfg(cargo-clippy)`、
   未用 import）收尾时一起清。
2. **宿主桥接（已完成）**：数据目录（`quiet-md/` 子目录）、语言
   （`embed::set_language`）、明暗（`embed::set_dark`）。Reminder 的 i18n
   仍是自己的文案表，quiet-md 的 `text`/`tr` 只服务编辑器内部。
3. **gpui-kit 替换**：只替换宿主层的通用件（对话框、输入框、弹出菜单按需），
   **不替换** quiet-md 的排版/块渲染 —— 那是这次移植的目的。
4. **嵌入**：`EditorView` 已提供；下一步把它接到任务备注与笔记窗口，
   先只读渲染验收排版，再开编辑。颜色 token 目前仍走 quiet-md 自己的
   `themes`，等视觉验收后再决定是否映射到宿主 `Tokens`。

## 升级上游

用上游新版本 `src/` 覆盖（保留 `Cargo.toml`、`src/lib.rs`、`src/editor/stats.rs`、
本文件、`.gitignore`），重放上面的剪枝、3 处内联与图标映射。
