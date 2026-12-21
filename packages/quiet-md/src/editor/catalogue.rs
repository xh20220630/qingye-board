//! 文档目录: the heading outline at the top left of the page, and the page
//! margins that make room for it.

use super::core::TITLE;
use super::overlays::FOLD_LEFT;
use super::render::{TOP, flattens, visible_with_gaps};
use super::view::{Editor, EditorEvent};
use crate::model::*;
use crate::feishu_theme::{self as theme, Theme};
use crate::editor_ui::{TipExt, TipSide, icon, ui_text};
use gpui::{prelude::FluentBuilder, *};
use std::cell::Cell;
use std::rc::Rc;

/// PAGE_MAIN_PADDING: the page's minimum side margin.
const PAD: f32 = 66.;
/// 嵌入宿主时宿主已经给了内边距，这里只留左侧 gutter 需要的宽度。
///
/// 不能低于 `-FOLD_LEFT + FOLD_W + 2 = 22`：窄窗口 `page_layout` 会用这个
/// 值当左右边距，正文列左缘就是距 pane 左边界 `PAD_EMBEDDED`。折叠箭头是
/// 页面内绝对定位元素（会被列表视口裁切），位于正文列 `-20..-8`；只有手柄
/// 走 deferred 浮层不受裁剪。留 12 时窗口一窄，箭头左半就被切掉（窗口拉宽
/// 后居中留白变大才恢复正常）。24 = 20 的 gutter + 4px 余量；由
/// `FOLD_LEFT` 推导，以后调箭头位置不会和页边距脱钩。
pub(crate) const PAD_EMBEDDED: f32 = -FOLD_LEFT + 4.;
/// CATALOGUE_MAX_UNFOLD_WIDTH.
const UNFOLD: f32 = 236.5;
/// EDITOR_MIN_EXTRUDING_WIDTH: the narrowest text column beside a pinned catalogue.
const EDITOR_MIN: f32 = 520.;
/// RESPONSE_MIN: the narrowest pinned catalogue.
const RESPONSE_MIN: f32 = 144.;
/// RESPONSE_MAX.
const RESPONSE_MAX: f32 = 265.;
/// Catalogue padding-top; the pin row (PIN_HEIGHT 40) sits below it.
const CAT_TOP: f32 = 54.;
const PIN_H: f32 = 40.;
/// 目录图标尺寸、与正文列的间距、上边距（都是可调的位置参数）。
///
/// 图标挂在正文列左侧：右缘离正文 `PIN_GAP`。展开 / 收起 / 窄屏浮层都共用
/// 这一个 x，页边距不够时会变成负值，图标落到正文外、宿主内边距里，
/// 而不是压在文字上。
const PIN_SIZE: f32 = 24.;
const PIN_GAP: f32 = 8.;
const PIN_TOP: f32 = 10.;
/// Item height: a 22px line plus 8px padding-bottom.
const ROW_H: f32 = 30.;
/// Indent per level.
const INDENT: f32 = 14.;
/// A heading this close below the viewport top already counts as current.
const ACTIVE_LINE: f32 = 90.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum CatMode {
    /// No headings: no catalogue at all.
    #[default]
    None,
    /// The list is shown in an area this wide.
    Pinned(f32),
    /// Only the 展开目录 button.
    Unpinned,
    /// The pane is too narrow to pin: show the manually opened list as an overlay.
    Forced,
}

/// Side margins of the text column and the catalogue state for one pane width.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PageLayout {
    pub ml: f32,
    pub mr: f32,
    /// Width of the text column.
    pub content: f32,
    pub cat: CatMode,
}

pub fn page_layout(o: f32, max: Option<f32>, has_cat: bool, pinned: bool) -> PageLayout {
    // 嵌入宿主的窄栏里，66px 的页边距会再叠一层宿主内边距，正文被挤成一条；
    // 收窄到只够放手柄的宽度。
    let pad = if crate::settings::embedded() { PAD_EMBEDDED } else { PAD };
    let centered = |cat| {
        let m = max.map_or(pad, |w| ((o - w) / 2.).max(pad));
        PageLayout { ml: m, mr: m, content: o - 2. * m, cat }
    };
    if !has_cat {
        return centered(CatMode::None);
    }
    if !pinned {
        return centered(CatMode::Unpinned);
    }
    if o < RESPONSE_MIN + pad + EDITOR_MIN + pad {
        return centered(CatMode::Forced);
    }
    let (ml, mr) = match max {
        None => (UNFOLD + pad, pad),
        Some(w) if o - pad >= UNFOLD + pad + EDITOR_MIN => {
            let a = (o - UNFOLD - pad).min(w);
            let l = o - a;
            if l / 2. < UNFOLD + pad {
                let l = l - UNFOLD;
                (UNFOLD + (l / 2.).max(pad), (l / 2.).max(pad))
            } else {
                (l / 2., l / 2.)
            }
        }
        Some(_) => (o - EDITOR_MIN - pad, pad),
    };
    PageLayout { ml, mr, content: o - ml - mr, cat: CatMode::Pinned(ml - pad) }
}

/// One catalogue row.
#[derive(Clone, Debug)]
pub struct CatEntry {
    pub id: BlockId,
    pub text: SharedString,
    /// 1 for the title and the top heading level present.
    pub level: usize,
    pub h1: bool,
    /// The page list item showing it (or the one hiding it).
    pub item: usize,
}

/// The title plus every heading outside tables and callouts, in page order.
/// Levels are ranks among the heading levels present, so a document of h2
/// and h4 indents only once.
pub fn entries(doc: &Document) -> Vec<CatEntry> {
    fn walk(list: &[Block], item: &mut usize, shown: bool, raw: &mut Vec<(BlockId, String, u8, usize)>) {
        if list.is_empty() {
            return;
        }
        let mut visible = vec![false; list.len()];
        if shown {
            visible_with_gaps(list, TOP).into_iter().for_each(|(i, _)| visible[i] = true);
        }
        for (i, b) in list.iter().enumerate() {
            let row = visible[i];
            if row {
                *item += 1;
            }
            if let BlockKind::Heading { level, .. } = b.kind {
                raw.push((b.id, b.text.text.clone(), level, *item));
            }
            match b.kind {
                BlockKind::Table(_) | BlockKind::Callout { .. } => {}
                _ => walk(&b.children, item, row && flattens(b), raw),
            }
        }
    }
    let mut raw = vec![];
    walk(&doc.blocks, &mut 0, true, &mut raw);
    if raw.is_empty() {
        return vec![];
    }
    // Numbered headings read "1.2 Title".
    let orders = super::core::heading_orders(&doc.blocks);
    for r in &mut raw {
        if let Some(o) = orders.get(&r.0) {
            r.1 = format!("{o} {}", r.1);
        }
    }
    let mut levels: Vec<u8> = raw.iter().map(|r| r.2).collect();
    levels.sort();
    levels.dedup();
    let title = crate::settings::display_title(&doc.title.text);
    // The 文档图标 leads the title entry.
    let title = match &doc.icon {
        Some(icon) => format!("{icon} {title}"),
        None => title.to_string(),
    };
    let mut out = vec![CatEntry { id: TITLE, text: title.into(), level: 1, h1: false, item: 0 }];
    out.extend(raw.into_iter().map(|(id, text, l, item)| CatEntry {
        id,
        text: text.replace('\n', " ").into(),
        level: levels.iter().position(|x| *x == l).unwrap_or(0) + 1,
        h1: l == 1,
        item,
    }));
    out
}

thread_local! {
    /// Last pane size any editor was laid out at, so a newly opened document
    /// gets its margins right on the first frame.
    static PANE: Cell<Size<Pixels>> = const { Cell::new(size(px(1012.), px(736.))) };
}

impl Editor {
    /// The text column's max width: a theme sets 标准 (max-width); 较宽 / 全宽 stay.
    pub(super) fn column_max(&self) -> Option<f32> {
        match self.page_width {
            crate::store::PageWidth::Standard => Some(crate::editor_theme::style().num("page.width")),
            w => w.max(),
        }
    }

    /// Pane size for this frame's layout (last frame's list viewport).
    pub(super) fn pane_size(&self) -> Size<Pixels> {
        let v = self.list.viewport_bounds().size;
        if v.width > px(0.) {
            PANE.with(|p| p.set(v));
            v
        } else {
            PANE.with(|p| p.get())
        }
    }

    /// 本帧排版用的宽度：缩放期间优先用宿主递进来的当前宽度，平时仍用
    /// 上一帧实测的视口宽度（静止时两者相同，宿主算错也影响不到排版）。
    pub(super) fn layout_width(&self) -> f32 {
        match self.pane_width_hint {
            Some(w) if self.resizing => w,
            _ => f32::from(self.pane_size().width),
        }
    }

    /// 宿主告知：本帧正文区宽度，以及窗口是否正在缩放。
    ///
    /// 只在值真的变了时重画，避免宿主每帧调用把编辑器一直标脏。
    pub fn set_viewport_hint(&mut self, width: f32, resizing: bool, cx: &mut Context<Self>) {
        let width = width.max(0.);
        let width_changed = !self.pane_width_hint.is_some_and(|w| (w - width).abs() < 0.5);
        if !width_changed && self.resizing == resizing {
            return;
        }
        self.pane_width_hint = Some(width);
        self.resizing = resizing;
        cx.notify();
    }

    /// Width of the text column.
    pub(super) fn content_width(&self) -> f32 {
        self.layout.content
    }

    /// How far a wide page-level table may reach past the text column on
    /// each side: to the page's minimum margin, as in Feishu, but not over
    /// a pinned catalogue (nor nearer to it than that margin).
    pub(super) fn bleed(&self) -> (f32, f32) {
        let l = match self.layout.cat {
            CatMode::Pinned(u) => self.layout.ml - PAD - u.min(RESPONSE_MAX),
            _ => self.layout.ml - PAD,
        };
        (l.max(0.), (self.layout.mr - PAD).max(0.))
    }

    /// Recomputes the outline and the page margins for this frame.
    pub(super) fn update_catalogue(&mut self) {
        if self.cat_generation != Some(self.core.generation) {
            self.cat_generation = Some(self.core.generation);
            self.cat_entries = Rc::new(entries(&self.core.doc));
        }
        let o = self.layout_width();
        self.layout = page_layout(o, self.column_max(), !self.cat_entries.is_empty(), self.cat_pinned);
    }

    /// Scroll-spy: the last heading at most 90px below the viewport top. A
    /// caret move without scrolling selects the heading above the caret.
    /// Runs at paint time, once this frame's block bounds are known; returns
    /// whether the active row changed.
    pub(super) fn update_active(&mut self) -> bool {
        let before = self.cat_active;
        self.spy();
        self.cat_active != before
    }

    fn spy(&mut self) {
        let top = self.list.logical_scroll_top();
        let scroll = (top.item_ix, f32::from(top.offset_in_item).to_bits());
        let head = self.core.sel.head.block;
        let entries = self.cat_entries.clone();
        if entries.is_empty() {
            self.cat_active = None;
            return;
        }
        let scrolled = self.cat_seen.0 != scroll;
        let moved = self.cat_seen.1 != head;
        self.cat_seen = (scroll, head);
        // A clicked entry stays active through its jump (even when the page
        // can't scroll it up to the top).
        if let Some(id) = self.cat_jump
            && entries.iter().any(|e| e.id == id)
            && !moved
        {
            if self.reveal.is_none() {
                self.cat_jump = None;
            }
            return;
        }
        self.cat_jump = None;
        if moved && !scrolled {
            let at = self.item_of_block(head);
            self.cat_active = entries.iter().rev().find(|e| e.item <= at).map(|e| e.id);
        } else if scrolled || self.cat_active.is_none_or(|id| !entries.iter().any(|e| e.id == id)) {
            let view = self.list.viewport_bounds();
            let bounds = self.block_bounds.borrow();
            self.cat_active = entries
                .iter()
                .rev()
                .find(|e| {
                    e.id == TITLE
                        || e.item < top.item_ix
                        || bounds.get(&e.id).is_some_and(|b| b.top() - view.top() <= px(ACTIVE_LINE))
                })
                .map(|e| e.id);
        }
    }

    fn item_of_block(&self, id: BlockId) -> usize {
        self.item_of(id).unwrap_or(0)
    }

    fn set_cat_pinned(&mut self, pinned: bool, cx: &mut Context<Self>) {
        self.cat_pinned = pinned;
        cx.emit(EditorEvent::Catalogue(pinned));
        cx.notify();
    }

    fn jump_to_heading(&mut self, id: BlockId, cx: &mut Context<Self>) {
        self.cat_active = Some(id);
        self.cat_jump = Some(id);
        if id == TITLE {
            self.list.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.) });
        } else {
            self.core.unfold_to(id);
            if self.core.dirty {
                self.core.dirty = false;
                cx.emit(super::view::EditorEvent::Changed);
            }
            self.reveal = Some((super::render::Reveal::Block(id), 0));
        }
        // 嵌入宿主时编辑器不自己滚（高度等于内容，滚动归宿主的容器）：
        // 把目标标题的窗口纵坐标冒给宿主，由宿主的滚动容器定位。
        let y = if id == TITLE {
            Some(0.)
        } else {
            self.block_rect(id).map(|b| f32::from(b.top()))
        };
        if let Some(y) = y {
            cx.emit(super::view::EditorEvent::ScrollTo(y));
        }
        cx.notify();
    }

    pub(super) fn render_catalogue(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mode = self.layout.cat;
        if mode == CatMode::None {
            return None;
        }
        let floating = mode == CatMode::Forced;
        let pinned = self.cat_pinned;
        // 图标始终贴正文列左侧：展开 / 收起（含窄屏的浮层）都是同一个 x，
        // 切换时图标不跳。窄屏页边距只有 12px，x 会是负值，图标落在正文外、
        // 宿主内边距里。
        let pin_left = self.layout.ml - PIN_GAP - PIN_SIZE;
        let pin = div()
            .id(SharedString::from(format!("cat-pin-{pinned}")))
            .absolute()
            .left(px(pin_left))
            .top(px(PIN_TOP))
            .size(px(PIN_SIZE))
            .rounded(px(4.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .group("cat-pin")
            .hover(|s| s.bg(Theme::fill_hover_strong()))
            .active(|s| s.bg(theme::ta(31, 35, 41, 0.2)))
            .child(
                icon(if pinned { "catalogue-collapse" } else { "catalogue-list" }, 18., Theme::icon())
                    .group_hover("cat-pin", |s| s.text_color(Theme::primary())),
            )
            .tip_label(if pinned { crate::settings::text("editor.hide.table.of.contents") } else { crate::settings::text("editor.show.table.of.contents") }.into(), TipSide::Above)
            .on_click(cx.listener(move |ed, _, _, cx| ed.set_cat_pinned(!pinned, cx)));

        let list_w = match mode {
            CatMode::Pinned(u) => Some(u.min(RESPONSE_MAX) - 4.),
            CatMode::Forced if floating => Some(UNFOLD),
            _ => None,
        };
        let pane = self.pane_size();
        // Below the cover while it is in view.
        let top = CAT_TOP + self.core.doc.cover.as_ref().map_or(0., |_| {
            let at = self.list.logical_scroll_top();
            if at.item_ix == 0 { (super::cover::cover_height(window) - f32::from(at.offset_in_item)).max(0.) } else { 0. }
        });
        let body = list_w.map(|w| self.catalogue_list(w, f32::from(pane.height) - top - PIN_H - 40., window, cx));
        Some(
            div()
                .id("catalogue")
                .absolute()
                .left_0()
                .top(px(top))
                .pl(px(4.))
                .pt(px(PIN_H))
                .block_mouse_except_scroll()
                .cursor(CursorStyle::Arrow)
                .when(list_w.is_none(), |d| d.w(px(42.)).h(px(PIN_H)).pt_0())
                .when(floating, |d| d.bg(theme::ta(255, 255, 255, 0.96)).rounded(px(10.)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(pin)
                .children(body)
                .into_any_element(),
        )
    }

    fn catalogue_list(&mut self, width: f32, max_h: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // Catalogue-only folding: hide everything deeper below a folded row.
        let entries = self.cat_entries.clone();
        let mut rows: Vec<(CatEntry, bool)> = vec![];
        let mut hide_below: Option<usize> = None;
        for (i, e) in entries.iter().enumerate() {
            if let Some(l) = hide_below {
                if e.level > l {
                    continue;
                }
                hide_below = None;
            }
            let parent = e.id != TITLE && entries.get(i + 1).is_some_and(|n| n.level > e.level);
            if parent && self.cat_collapsed.contains(&e.id) {
                hide_below = Some(e.level);
            }
            rows.push((e.clone(), parent));
        }
        let active = self.cat_active;
        if active != self.cat_shown_active {
            self.cat_shown_active = active;
            if let Some(ix) = rows.iter().position(|(e, _)| Some(e.id) == active) {
                self.cat_scroll.scroll_to_item(ix, ScrollStrategy::Top);
            }
        }
        let collapsed = self.cat_collapsed.clone();
        let text_w = width - 11.;
        let mut style = window.text_style();
        // 目录需要先测量行宽，按正文所用的宿主字体计算省略位置。
        style.font_family = crate::embed::ui_font().into();
        let entity = cx.entity();
        let n = rows.len();
        let rows = Rc::new(rows);
        let list = uniform_list("catalogue-list", n, move |range, window, _| {
            range
                .map(|ix| {
                    let (e, parent) = &rows[ix];
                    let folded = collapsed.contains(&e.id);
                    let title = e.id == TITLE;
                    let size = if title { 14. } else { 13. };
                    let indent = INDENT * (e.level - 1) as f32;
                    let avail = text_w - indent - 16.;
                    let runs = crate::editor_ui::ui_runs(&e.text, &TextStyle { font_size: px(size).into(), ..style.clone() }, &[], style.color);
                    let full_w = window.text_system().shape_line(e.text.clone(), px(size), &runs, None).width;
                    // The outline: quiet secondary rows, the current one in full text colour.
                    let on = Some(e.id) == active;
                    let color = if on { Theme::text() } else { Theme::text_caption() };
                    let (id, ent, ent2) = (e.id, entity.clone(), entity.clone());
                    let group = SharedString::from(format!("cat-row-{ix}"));
                    let row = div()
                        .id(("cat-row", ix))
                        .group(group.clone())
                        .w(px(text_w))
                        .h(px(ROW_H))
                        .pb(px(8.))
                        .pl(px(indent))
                        .flex()
                        .cursor_pointer()
                        .child(
                            div()
                                .id(("cat-fold", ix))
                                .flex_none()
                                .w(px(16.))
                                .h(px(22.))
                                .px(px(3.))
                                .py(px(6.))
                                .when(*parent, |d| {
                                    d.child(
                                        div()
                                            .size(px(10.))
                                            .when(!folded, |d| d.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.)))
                                            .child(
                                                icon(if folded { "triangle-right" } else { "triangle-down" }, 10., Theme::icon())
                                                    .hover(|s| s.text_color(Theme::text())),
                                            ),
                                    )
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        ent2.update(cx, |ed, cx| {
                                            if !ed.cat_collapsed.remove(&id) {
                                                ed.cat_collapsed.insert(id);
                                            }
                                            cx.notify();
                                        });
                                    })
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h(px(22.))
                                .text_size(px(size))
                                .line_height(px(22.))
                                .when(title || e.h1 || on, |d| d.font_weight(FontWeight::SEMIBOLD))
                                .text_color(color)
                                .hover(|s| s.text_color(Theme::text()))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(ui_text(e.text.clone())),
                        )
                        .on_click(move |_, _, cx| ent.update(cx, |ed, cx| ed.jump_to_heading(id, cx)));
                    if f32::from(full_w) > avail { row.tip_label(e.text.to_string(), TipSide::Right) } else { row }
                })
                .collect()
        })
        .track_scroll(&self.cat_scroll)
        .w(px(width - 11.))
        .h(px((n as f32 * ROW_H + 22.).min(max_h.max(ROW_H))))
        .pb(px(22.));
        div().w(px(width)).child(list).into_any_element()
    }
}

