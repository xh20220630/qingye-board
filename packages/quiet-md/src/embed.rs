//! 宿主嵌入层。
//!
//! 宿主只需要做两件事：
//!
//! 1. 启动时调用 [`init`]，告诉 quiet-md 自己的数据目录（偏好、附件都在里面）；
//! 2. 用 [`EditorView`] 把一段 Markdown 或一篇 `Document` 包成 `Entity`，
//!    塞进自己的容器里，就像 `gpui-notion` 的 `NotionEditor` 那样。
//!
//! 这一层刻意**不依赖 Reminder**：宿主传路径、传语言、传明暗，quiet-md 不反向
//! 引用宿主，所以 qdiff 之类的其它 app 也能直接用。

use gpui::*;
use std::path::{Path, PathBuf};

use crate::editor::{Editor, EditorEvent};
use crate::model::Document;
pub use crate::model::BlockKind;
use crate::settings::{self, Lang};
use crate::store::Store;
pub use crate::store::PageWidth;
pub use crate::editor_theme::HeadingTypography as H1Style;

/// 宿主启动时调用一次（创建任何编辑器之前）。
///
/// `root` 是 quiet-md 库的根目录：`preferences.json`、附件（`.assets/`）都放在
/// 它下面。这里用 [`Store::pin_root_dir`]，**不会**改写独立 Quiet.md 应用的
/// `library.json`（那是它自己的库位置）。
pub fn init(root: PathBuf, cx: &mut App) {
    let _ = std::fs::create_dir_all(&root);
    Store::pin_root_dir(root);
    // 嵌入模式：标题 / 封面 / 大页边距由宿主负责，编辑器只画正文。
    settings::set_embedded(true);
    // 上游独立 app 在外壳里注册这些；剪掉外壳后必须由嵌入层补上，
    // 否则退格/删除、方向键、图床解码这些都不生效。
    crate::input::bind_keys(cx);
    crate::editor::keymap::bind_keys(cx);
    crate::editor::image::bind_keys(cx);
    crate::editor::image::init_pictures(cx);
    settings::load();
    crate::editor::math::load_fonts(cx);
}

/// 字体由宿主在创建第一个编辑器前解析一次，绘制与测量路径不重复访问系统字库。
/// 系统字体仍是样式表中的通用名，导出文档不会携带本机选中的字族。
static HOST_FONT: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// 首次调用固定宿主字族。明暗切换只改颜色，不能使已缓存的字形测量结果失效。
pub fn init_ui_font(family: &'static str) {
    if HOST_FONT.set(family).is_ok() {
        crate::themes::touch();
    }
}

pub(crate) fn ui_font() -> &'static str {
    if settings::embedded() {
        HOST_FONT.get().copied().unwrap_or(crate::theme::UI_FONT)
    } else {
        crate::theme::UI_FONT
    }
}

/// 宿主想恢复 quiet-md 的独立页面外观时调用（默认 `init` 已置为嵌入）。
pub fn set_embedded(on: bool) {
    settings::set_embedded(on);
    crate::themes::touch();
}

/// 页宽偏好换算后的正文列最大宽度（`None` = 全宽）。
///
/// 和编辑器排版用的是同一份主题值（`page.width`），宿主拿它对齐标题这类
/// 页面级元素时，不会出现"标题按 820、正文按别的宽度"的错位。
pub fn page_width_max(width: PageWidth) -> Option<f32> {
    match width {
        PageWidth::Standard => Some(crate::editor_theme::style().num("page.width")),
        w => w.max(),
    }
}

/// 正文列左右的最小页边距（px）。标题要在同一份宽度里先收掉它再居中。
pub fn page_pad() -> f32 {
    if settings::embedded() {
        crate::editor::PAD_EMBEDDED
    } else {
        66.0
    }
}

/// 宿主提供的附件入库函数：`(bytes, ext, name) -> Markdown 相对路径`。
pub type AssetImport =
    dyn Fn(&[u8], &str, Option<&str>) -> Result<String, String> + Send + Sync + 'static;
/// 宿主提供的附件解析函数：Markdown 相对路径 → 本地文件。
pub type AssetResolve = dyn Fn(&str) -> Option<PathBuf> + Send + Sync + 'static;

static ASSET_IMPORT: std::sync::RwLock<Option<std::sync::Arc<AssetImport>>> =
    std::sync::RwLock::new(None);
static ASSET_RESOLVE: std::sync::RwLock<Option<std::sync::Arc<AssetResolve>>> =
    std::sync::RwLock::new(None);

/// 把附件读写接到宿主的统一实现上（Reminder 用 `attachments/`，两个编辑器共用）。
///
/// 设置后 quiet-md 不再往自己的 `.assets` 写图片 / 文件，Markdown 里也只记
/// 宿主给的相对路径（如 `attachments/<hash>.jpg`）。
pub fn set_asset_hooks(import: std::sync::Arc<AssetImport>, resolve: std::sync::Arc<AssetResolve>) {
    *ASSET_IMPORT.write().unwrap_or_else(|e| e.into_inner()) = Some(import);
    *ASSET_RESOLVE.write().unwrap_or_else(|e| e.into_inner()) = Some(resolve);
}

/// 宿主是否接管了附件入库。
pub(crate) fn import_asset(
    bytes: &[u8],
    ext: &str,
    name: Option<&str>,
) -> Option<Result<String, String>> {
    ASSET_IMPORT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|import| import(bytes, ext, name))
}

/// 宿主是否能解析这个附件路径。
pub(crate) fn resolve_asset(src: &str) -> Option<PathBuf> {
    ASSET_RESOLVE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|resolve| resolve(src))
}

/// 主程序的语言代码（`zh-CN` / `en` / `ja` …）→ quiet-md 的 `Lang`。
pub fn lang_from(code: &str) -> Lang {
    Lang::from_code(code).unwrap_or(Lang::En)
}

/// 跟随宿主切换界面语言（quiet-md 的文案表是编译进去的，切换即生效）。
pub fn set_language(code: &str) {
    settings::show_lang(lang_from(code));
}

/// 跟随宿主的明暗外观；返回是否真的变了（变了要重绘编辑器）。
pub fn set_dark(dark: bool) -> bool {
    let changed = crate::theme::set_dark(dark);
    if changed {
        crate::themes::touch();
    }
    changed
}

/// 跟随宿主的品牌色：`light` / `dark` 各是 `(base, hover)`（`0xRRGGBB`）。
///
/// 勾选框、选中态、主按钮、倒计时弹窗的强调色都从这里取；不调用则沿用
/// quiet-md 主题自带的蓝色，与宿主「主色方案」无关。
pub fn set_accent(light: (u32, u32), dark: (u32, u32)) {
    crate::theme::set_accent(light, dark);
    crate::themes::touch();
}

/// 正文一级标题的完整排版（宿主把笔记标题对齐到 H1 用）。
///
/// 必须和编辑器 `R::spec_for` / `R::spec_for_feishu` 画 H1 时用的
/// [`crate::editor_theme::heading_typography`] 同源。以前这里只读 active
/// style 的 `h1.*`：嵌入宿主时 `settings::feishu()`（preferences）与已载入
/// 的 style 可能不是同一套 base，标题就会拿到 Craft 的 21/27/700，正文 H1
/// 却是飞书的 26/36.4/500，字号、粗细、行距三样全对不上。
pub fn h1_style() -> H1Style {
    crate::editor_theme::heading_typography(1)
}

/// 兼容旧调用：字号、行高、字重三元组。新代码请用 [`h1_style`]（多一个字距）。
pub fn h1_metrics() -> (f32, f32, f32) {
    let s = h1_style();
    (s.size, s.line_height, s.weight)
}

/// 宿主弹窗要编辑的一条提醒（与文档里的 `InlineReminder` 同形）。
///
/// 放在嵌入层是为了让宿主不依赖编辑器的内部模型：日期、提前量、是否整天
/// 都由宿主弹窗决定，编辑器只负责写回文档。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReminderEdit {
    /// 事件发生时刻（毫秒）。
    pub expire: i64,
    /// 弹提醒的时刻（毫秒）。
    pub notify: i64,
    pub should_notify: bool,
    pub whole_day: bool,
}

/// [`EditorView`] 变化事件。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EditorViewEvent {
    /// 文档内容变了（宿主据此标脏 / 落库）。
    Changed,
    Save,
    SetReading(bool),
    /// 在文档最开头按退格：宿主可以把焦点交回自己的标题输入框。
    BackspaceAtStart,
    /// 目录点击：目标标题的窗口纵坐标（px），宿主据此滚动自己的容器。
    ScrollTo(f32),
    /// 块菜单 / 工具栏的「创建副本」：宿主自己复制当前文档。
    Duplicate,
    /// 日期提醒被点开：交给宿主弹窗编辑（两边只留一个弹窗）。
    ///
    /// `at` 是提醒 chip 在窗口里的位置，宿主据此摆浮层；`reminder` 是当前值。
    PickTime {
        at: Point<Pixels>,
        reminder: ReminderEdit,
    },
    /// 弹窗开着时文档滚动：chip 的新窗口位置。
    PickTimeMoved { at: Point<Pixels> },
}

/// 一篇文档里到点要提醒的位置。
///
/// 宿主拿它去自己的任务系统里生成真实提醒（到点弹窗），编辑器只负责
/// 「文档里写了什么」，不负责调度。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteAlert {
    /// `"rm"`：行内日期提醒；`"cd"`：倒计时。
    pub kind: &'static str,
    /// 事件发生时刻（毫秒），任务列表里展示的到期时间。
    pub due_ms: i64,
    /// 该弹提醒的时刻（毫秒）。
    pub notify_ms: i64,
}

fn collect_alerts(blocks: &[crate::model::Block], out: &mut Vec<NoteAlert>) {
    for b in blocks {
        if let crate::model::BlockKind::Countdown(cd) = &b.kind {
            // `duration` 是"设定秒数 + 1"（见 `Countdown` 与 `remaining`），
            // 显示归零发生在 start + round(duration) 秒。
            if cd.notify && cd.start > 0 && cd.duration > 0. {
                let due = cd.start as i64 + (cd.duration.round() as i64) * 1000;
                out.push(NoteAlert { kind: "cd", due_ms: due, notify_ms: due });
            }
        }
        for (_, marks) in b.text.spans() {
            let Some(crate::model::Inline {
                kind: crate::model::InlineKind::Reminder(r),
                ..
            }) = marks.inline.as_ref()
            else {
                continue;
            };
            if r.should_notify {
                out.push(NoteAlert { kind: "rm", due_ms: r.expire, notify_ms: r.notify });
            }
        }
        collect_alerts(&b.children, out);
    }
}

impl EditorView {
    /// 文档里的提醒（只收开启了提醒的）。
    ///
    /// 宿主每次落库后调一次，把结果同步成任务；文档里删掉提醒，任务也就
    /// 该跟着消失（宿主按 id 前缀做差集）。
    pub fn alerts(&self, cx: &App) -> Vec<NoteAlert> {
        let document = self.document(cx);
        let mut out = Vec::new();
        collect_alerts(&document.blocks, &mut out);
        out
    }
}

/// 把 quiet-md 的 [`Editor`] 包成一个可以直接 `child()` 进宿主容器的实体。
///
/// 排版、块渲染全在 `Editor` 里；这一层只负责：
/// * 用 Markdown / `Document` 建编辑器；
/// * 转发焦点；
/// * 把 `EditorEvent::Changed` 往上冒泡成 [`EditorViewEvent`]。
pub struct EditorView {
    editor: Entity<Editor>,
    /// 从库里打开的文档 id（`from_markdown` / `from_document` 时为 None）。
    doc_id: Option<String>,
    dirty: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<EditorViewEvent> for EditorView {}

impl EditorView {
    /// 从 Markdown 建一个编辑器（任务备注、临时预览都走这条）。
    pub fn from_markdown(
        text: &str,
        title: &str,
        modified: u64,
        page_width: PageWidth,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut doc = crate::markdown::parse_file(text, title, None);
        // Markdown 没有倒计时 / 日期提醒的语法，还原本层写出的标记
        // （见 `persist`），否则「保存 → 重新打开」会把它们丢掉。
        persist::decode(&mut doc);
        Self::from_document(doc, modified, page_width, window, cx)
    }

    /// 从已经解析好的 [`Document`] 建编辑器。
    pub fn from_document(
        doc: Document,
        modified: u64,
        page_width: PageWidth,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor = cx.new(|cx| Editor::new(doc, modified, page_width, window, cx));
        let sub = cx.subscribe_in(&editor, window, |this: &mut Self, _, ev: &EditorEvent, _, cx| {
            match ev {
                EditorEvent::Save => cx.emit(EditorViewEvent::Save),
                EditorEvent::Mode(read) => cx.emit(EditorViewEvent::SetReading(*read)),
                EditorEvent::Changed => {
                    if this.editor.update(cx, |e,cx| e.reject_read_only_edit(cx)) {return}
                    this.dirty = true;
                    cx.emit(EditorViewEvent::Changed);
                }
                EditorEvent::BackspaceAtStart => cx.emit(EditorViewEvent::BackspaceAtStart),
                EditorEvent::ScrollTo(y) => cx.emit(EditorViewEvent::ScrollTo(*y)),
                EditorEvent::Duplicate => cx.emit(EditorViewEvent::Duplicate),
                EditorEvent::PickTime { at, reminder } => {
                    cx.emit(EditorViewEvent::PickTime {
                        at: *at,
                        reminder: ReminderEdit {
                            expire: reminder.expire,
                            notify: reminder.notify,
                            should_notify: reminder.should_notify,
                            whole_day: reminder.whole_day,
                        },
                    })
                }
                EditorEvent::PickTimeMoved { at } => {
                    cx.emit(EditorViewEvent::PickTimeMoved { at: *at })
                }
                _ => {}
            }
        });
        Self {
            editor,
            doc_id: None,
            dirty: false,
            _subs: vec![sub],
        }
    }

    /// 从 quiet-md 库里打开一篇文档（`Store::pin_root_dir` 之后可用）。
    pub fn open(
        doc_id: &str,
        page_width: PageWidth,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<Self> {
        let store = Store::open()?;
        let doc = store.load(doc_id)?;
        let mut view = Self::from_document(doc, 0, page_width, window, cx);
        view.doc_id = Some(doc_id.to_string());
        Ok(view)
    }

    /// 内部编辑器（宿主想调它的公开 API 时用）。
    pub fn editor(&self) -> &Entity<Editor> {
        &self.editor
    }

    /// 从库里打开的文档 id。
    pub fn doc_id(&self) -> Option<&str> {
        self.doc_id.as_deref()
    }

    /// 自上次创建 / 清脏以来是否有编辑。
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// 宿主落库后调用。
    pub fn clear_dirty(&mut self) {
        self.dirty = false;
    }

    /// 当前文档（宿主自己序列化时用）。
    pub fn document(&self, cx: &App) -> Document {
        self.editor.read(cx).core.doc.clone()
    }

    /// 正文内容的估算总高度（px）。宿主据此让编辑器按内容长高，把滚动交给
    /// 自己的容器（标题 + 正文一起滚，滚动条在窗口层）。
    pub fn content_height(&self, cx: &App) -> f32 {
        self.editor.read(cx).content_height()
    }

    /// 宿主每帧告知正文区当前宽度，以及窗口是否正在缩放（zoom 动画 / 拖边缘）。
    ///
    /// 元素自己的 `viewport_bounds()` 要等本帧布局完才更新，缩放期间渲染
    /// 只能拿上一帧的宽度排版，正文看着比标题栏慢半拍。宿主知道窗口与各栏
    /// 宽度，递进来就能当帧排版；同时缩放期间先收起编辑器的浮条。
    pub fn set_viewport_hint(&self, width: f32, resizing: bool, cx: &mut App) {
        self.editor
            .update(cx, |editor, cx| editor.set_viewport_hint(width, resizing, cx));
    }

    /// 当前文档序列化成 Markdown（宿主落库用）。
    ///
    /// 用 `in_place`：不写 `# 标题`（标题由宿主单独存），图片 / 文件保留原始
    /// src，正好和 `from_markdown` 对称。
    pub fn markdown(&self, cx: &App) -> String {
        let mut doc = self.editor.read(cx).core.doc.clone();
        // 倒计时 / 行内日期提醒在 Markdown 里没有语法：先编码成可读回的
        // 标记，再交给 Markdown writer（与 `from_markdown` 的 decode 对称）。
        persist::encode(&mut doc);
        crate::markdown::export(
            &doc,
            &crate::markdown::Options {
                in_place: true,
                ..Default::default()
            },
        )
        .text
    }

    /// 把焦点交给正文（新建笔记 / 列表回车时）。
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.focus_handle(cx).focus(window, cx);
    }

    /// 只读渲染（阅读模式）：看排版、不接受输入。
    pub fn set_read_only(&mut self, read_only: bool, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            editor.set_read_only(read_only, cx);
        });
    }

    /// 宿主弹窗确认后回填整条提醒。
    ///
    /// 编辑器自己不弹月历：点开提醒时发 [`EditorViewEvent::PickTime`]，
    /// 宿主用它那套（与任务详情同源的）弹窗编辑，选完再调这里写回文档。
    pub fn set_reminder(
        &self,
        reminder: ReminderEdit,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.editor.update(cx, |editor, cx| {
            editor.set_reminder(
                crate::model::InlineReminder {
                    expire: reminder.expire,
                    notify: reminder.notify,
                    should_notify: reminder.should_notify,
                    whole_day: reminder.whole_day,
                },
                window,
                cx,
            )
        });
    }

    /// 宿主弹窗被取消：丢掉待回填的目标，不动文档。
    pub fn clear_reminder_pick(&self, cx: &mut App) {
        self.editor
            .update(cx, |editor, cx| editor.clear_reminder_pick(cx));
    }
}

impl Focusable for EditorView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.read(cx).focus.clone()
    }
}

impl Render for EditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 上游在窗口根每帧调一次：图床（悬空图片重建、缩放变化）靠它续命。
        crate::editor::image::frame_drawn(window, cx);
        div().size_full().child(self.editor.clone())
    }
}

/// 把任意路径转成 quiet-md 可用的库根目录（宿主数据目录下的一层子目录）。
pub fn library_root(data_dir: impl AsRef<Path>) -> PathBuf {
    data_dir.as_ref().join("quiet-md")
}

/// Markdown 持久化：宿主用 Markdown 存正文，但倒计时块和行内日期提醒在
/// Markdown 里没有语法（上游遇到倒计时直接写空），保存一次就会丢。
///
/// 这里在**嵌入层的边界**做一次对称转换，编辑器内部与 docxml 存储路径不变：
///
/// * 倒计时 → 代码块：首行 `quiet-md-countdown` 标记，其后是 `key=value` 行；
/// * 日期提醒 → 原始 `<time …>…</time>` 文本（读回时按属性还原成行内对象）。
///
/// `encode` 写、`decode` 读，`from_markdown` / `markdown` 各调一次。
mod persist {
    use crate::model::{
        Block, BlockKind, Countdown, Document, InlineKind, InlineReminder, Marks, RichText, Run,
    };

    /// 倒计时块在 Markdown 里的标记行（围栏语言会被解析器归一到
    /// “Plain Text”，所以识别靠正文第一行）。
    const MARKER: &str = "quiet-md-countdown";
    /// 行内对象的占位字符（与 `editor::core::EQUATION` 同一个）。
    const PLACEHOLDER: char = '\u{fffc}';

    pub(super) fn encode(doc: &mut Document) {
        encode_blocks(&mut doc.blocks);
    }

    pub(super) fn decode(doc: &mut Document) {
        decode_blocks(&mut doc.blocks);
    }

    // ---- 写

    fn encode_blocks(blocks: &mut [Block]) {
        for block in blocks.iter_mut() {
            if let BlockKind::Countdown(c) = &block.kind {
                let text = format!("{MARKER}\n{}", payload(c));
                block.kind = BlockKind::Code {
                    lang: MARKER.into(),
                    caption: None,
                    wrap: false,
                };
                block.text = RichText::plain(text);
                block.children.clear();
                continue;
            }
            encode_text(&mut block.text);
            encode_blocks(&mut block.children);
            if let BlockKind::Table(t) = &mut block.kind {
                for row in &mut t.rows {
                    for cell in row {
                        encode_blocks(&mut cell.blocks);
                    }
                }
            }
        }
    }

    fn encode_text(rt: &mut RichText) {
        if !rt.text.contains(PLACEHOLDER) {
            return;
        }
        let mut text = String::with_capacity(rt.text.len());
        let mut runs: Vec<Run> = Vec::new();
        let mut pos = 0;
        for run in &rt.runs {
            let slice = &rt.text[pos..pos + run.len];
            pos += run.len;
            let mut marks = run.marks.clone();
            let reminder = matches!(&marks.inline, Some(i) if matches!(i.kind, InlineKind::Reminder(_)));
            if reminder {
                let xml = marks.inline.as_ref().map(|i| i.xml.clone()).unwrap_or_default();
                let start = text.len();
                for ch in slice.chars() {
                    if ch == PLACEHOLDER {
                        text.push_str(&xml);
                    } else {
                        text.push(ch);
                    }
                }
                marks.inline = None;
                push_run(&mut runs, text.len() - start, marks);
            } else {
                text.push_str(slice);
                push_run(&mut runs, slice.len(), marks);
            }
        }
        rt.text = text;
        rt.runs = runs;
    }

    fn payload(c: &Countdown) -> String {
        format!(
            "duration={}\nstart={}\nnotify={}\ncolor={}\nby_date={}\ndhms={},{},{},{}\ndate={}\ntime={}",
            c.duration, c.start, c.notify, c.color, c.by_date, c.dhms[0], c.dhms[1], c.dhms[2], c.dhms[3], c.date, c.time
        )
    }

    // ---- 读

    fn decode_blocks(blocks: &mut [Block]) {
        for block in blocks.iter_mut() {
            if let BlockKind::Code { .. } = &block.kind
                && let Some(c) = parse_payload(&block.text.text)
            {
                block.kind = BlockKind::Countdown(c);
                block.text = RichText::default();
                block.children.clear();
                continue;
            }
            decode_text(&mut block.text);
            decode_blocks(&mut block.children);
            if let BlockKind::Table(t) = &mut block.kind {
                for row in &mut t.rows {
                    for cell in row {
                        decode_blocks(&mut cell.blocks);
                    }
                }
            }
        }
    }

    fn decode_text(rt: &mut RichText) {
        if !rt.text.contains("<time ") {
            return;
        }
        let tokens = time_tokens(&rt.text);
        if tokens.is_empty() {
            return;
        }
        let starts: Vec<usize> = {
            let mut at = 0;
            rt.runs
                .iter()
                .map(|run| {
                    let start = at;
                    at += run.len;
                    start
                })
                .collect()
        };
        let mut text = String::with_capacity(rt.text.len());
        let mut runs: Vec<Run> = Vec::new();
        let (mut i, mut run_ix, mut token_ix) = (0, 0, 0);
        while i < rt.text.len() {
            if let Some((_, end, reminder)) = tokens.get(token_ix).filter(|t| t.0 == i) {
                while run_ix + 1 < starts.len() && i >= starts[run_ix + 1] {
                    run_ix += 1;
                }
                let mut marks = rt.runs[run_ix].marks.clone();
                marks.inline = Some(crate::docxml::to_inline(InlineKind::Reminder(*reminder)));
                text.push(PLACEHOLDER);
                push_run(&mut runs, PLACEHOLDER.len_utf8(), marks);
                i = *end;
                token_ix += 1;
                continue;
            }
            while run_ix + 1 < starts.len() && i >= starts[run_ix + 1] {
                run_ix += 1;
            }
            let ch = rt.text[i..].chars().next().unwrap_or_default();
            let marks = rt.runs[run_ix].marks.clone();
            text.push(ch);
            push_run(&mut runs, ch.len_utf8(), marks);
            i += ch.len_utf8();
        }
        rt.text = text;
        rt.runs = runs;
    }

    fn parse_payload(s: &str) -> Option<Countdown> {
        let mut lines = s.lines();
        if lines.next()?.trim() != MARKER {
            return None;
        }
        let mut c = Countdown::default();
        for line in lines {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "duration" => c.duration = value.parse().ok()?,
                "start" => c.start = value.parse().ok()?,
                "notify" => c.notify = matches!(value, "true" | "1"),
                "color" => c.color = value.to_string(),
                "by_date" => c.by_date = matches!(value, "true" | "1"),
                "dhms" => {
                    for (i, part) in value.split(',').take(4).enumerate() {
                        c.dhms[i] = part.trim().parse().ok()?;
                    }
                }
                "date" => c.date = value.to_string(),
                "time" => c.time = value.to_string(),
                _ => {}
            }
        }
        Some(c)
    }

    /// `<time …>label</time>` 的范围与它表示的提醒。
    fn time_tokens(text: &str) -> Vec<(usize, usize, InlineReminder)> {
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(offset) = text[from..].find("<time ") {
            let start = from + offset;
            let Some(close) = text[start..].find("</time>") else {
                break;
            };
            let end = start + close + "</time>".len();
            if let Some(reminder) = parse_time(&text[start..end]) {
                out.push((start, end, reminder));
            }
            from = end;
        }
        out
    }

    fn parse_time(xml: &str) -> Option<InlineReminder> {
        let expire = attr(xml, "expire-time")?.trim().parse().ok()?;
        let notify = attr(xml, "notify-time")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(expire);
        Some(InlineReminder {
            expire,
            notify,
            should_notify: attr(xml, "should-notify") != Some("false"),
            whole_day: attr(xml, "is-whole-day") == Some("true"),
        })
    }

    fn attr<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
        let pat = format!("{name}=\"");
        let start = xml.find(&pat)? + pat.len();
        let rest = &xml[start..];
        Some(&rest[..rest.find('"')?])
    }

    fn push_run(runs: &mut Vec<Run>, len: usize, marks: Marks) {
        if len == 0 {
            return;
        }
        match runs.last_mut() {
            Some(last) if last.marks == marks => last.len += len,
            _ => runs.push(Run { len, marks }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::persist;
    use crate::model::{
        Block, BlockKind, Countdown, Document, InlineKind, InlineReminder, Marks, RichText,
    };

    fn round_trip(doc: Document) -> Document {
        let mut copy = doc;
        persist::encode(&mut copy);
        let markdown = crate::markdown::export(
            &copy,
            &crate::markdown::Options {
                in_place: true,
                ..Default::default()
            },
        )
        .text;
        let mut back = crate::markdown::parse_file(&markdown, "", None);
        persist::decode(&mut back);
        back
    }

    #[test]
    fn countdown_survives_markdown() {
        let countdown = Countdown {
            duration: 3600.5,
            start: 1_700_000_000_000,
            notify: false,
            color: "#FF8800".into(),
            by_date: true,
            dhms: [1, 2, 3, 4],
            date: "2026-10-23".into(),
            time: "14:00".into(),
        };
        let doc = Document {
            blocks: vec![Block::new(
                BlockKind::Countdown(countdown.clone()),
                RichText::default(),
            )],
            ..Default::default()
        };
        match &round_trip(doc).blocks[0].kind {
            BlockKind::Countdown(back) => assert_eq!(back, &countdown),
            other => panic!("countdown came back as {other:?}"),
        }
    }

    #[test]
    fn inline_reminder_survives_markdown() {
        let reminder = InlineReminder {
            expire: 1_761_200_000_000,
            notify: 1_761_199_700_000,
            should_notify: false,
            whole_day: true,
        };
        let mut text = RichText::default();
        text.push("前 ", Marks::default());
        text.push(
            "\u{fffc}",
            Marks {
                inline: Some(crate::docxml::to_inline(InlineKind::Reminder(reminder))),
                ..Default::default()
            },
        );
        text.push(" 后", Marks::default());
        let doc = Document {
            blocks: vec![Block::new(BlockKind::Text, text)],
            ..Default::default()
        };
        let back = round_trip(doc);
        let block = &back.blocks[0];
        assert_eq!(block.text.text, "前 \u{fffc} 后");
        let inline = block
            .text
            .spans()
            .find_map(|(_, marks)| marks.inline.clone())
            .expect("the reminder should come back as an inline object");
        assert!(matches!(inline.kind, InlineKind::Reminder(r) if r == reminder));
    }
}

/// GXboard keeps the title outside the body and supports older Markdown-only records.
pub fn decode_note(body: &str, xml: Option<&str>, title: &str) -> Document {
    if let Some(mut doc) = xml.and_then(|s| crate::docxml::parse(s).ok()) {
        doc.title = crate::model::RichText::plain(title);
        return doc;
    }
    let mut doc = crate::markdown::parse_file(body, title, None);
    persist::decode(&mut doc);
    doc
}

pub fn encode_note(mut doc: Document, original: &str) -> (String, String) {
    let front = crate::markdown::front_matter(original.trim_start_matches('\u{feff}')).0;
    doc.title = crate::model::RichText::plain("");
    let xml = crate::docxml::serialize(&doc);
    persist::encode(&mut doc);
    let options = crate::markdown::Options { in_place: true, ..Default::default() };
    let body = crate::markdown::export(&doc, &options).text;
    (format!("{front}{body}"), xml)
}

impl EditorView {
    pub fn open_note(
        body: &str,
        xml: Option<&str>,
        title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::from_document(decode_note(body, xml, title), 0, PageWidth::Full, window, cx)
    }

    pub fn snapshot(&self, original: &str, cx: &App) -> (String, String) {
        encode_note(self.document(cx), original)
    }
}
