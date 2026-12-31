//! 远端 Shell。每台主机一组 PTY，后台只负责解析输出，绘制与输入绑定当前组。
mod exports;
use super::*;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize};
use std::{
    io::{Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

#[derive(Default)]
pub(super) struct Sessions {
    items: Vec<Session>,

    pane_size: Size<Pixels>,
    index: usize,
    peer: Option<usize>,
    right: bool,

    closing: bool,
    // 多行粘贴只保存在当前窗格，切换会话、焦点目标后撤销本次确认。
    pending_paste: Option<String>,
    failure: String,
    zoom: i8,
    light: bool,
    searching: bool,
    exports_open: bool,
    composing: String,
    last_search: String,
    match_index: usize,
}

impl Sessions {
    fn active(&self) -> usize {
        self.peer.filter(|_| self.right).unwrap_or(self.index)
    }
    fn select(&mut self, i: usize) {
        if self.active() != i {
            self.hide_exports();
        }
        self.pending_paste = None;
        self.right = self.peer == Some(i);
        if !self.right {
            self.index = i;
        }
        self.closing = false;
        self.searching = false;
        self.composing.clear();
        self.last_search.clear();
    }
    fn merge(&mut self) {
        self.index = self.active();
        self.peer = None;
        self.right = false;
    }
}

#[derive(Clone, Copy)]
struct Grid {
    rows: u16,
    cols: u16,
    font: f32,
    cell: f32,
    line: f32,
    light: bool,
}
impl Grid {
    fn locate(self, origin: Point<Pixels>, p: Point<Pixels>) -> (u16, u16) {
        let offset = p - origin;
        let row = (offset.y.as_f32() / self.line)
            .floor()
            .clamp(0., self.rows as f32 - 1.);
        let col = (offset.x.as_f32() / self.cell)
            .round()
            .clamp(0., self.cols as f32);
        (row as u16, col as u16)
    }
    fn bg(self) -> u32 {
        if self.light { 0xfdfdfe } else { 0x111113 }
    }
    fn fg(self) -> u32 {
        if self.light { 0x202223 } else { 0xf2f3f4 }
    }
    // 应用主题只影响终端容器。网格按会话底色决定光标和选区，保留命令行程序的 ANSI 色。
    fn color(self, color: vt100::Color, default: u32) -> u32 {
        if self.light
            && let vt100::Color::Idx(i @ 0..=15) = color
        {
            return [
                0x202223, 0xb43c35, 0x157159, 0x965712, 0x195eaa, 0xb54376, 0x117082, 0x54595f,
                0x787979, 0xc73636, 0x16815e, 0xa16717, 0x186bc1, 0xc14577, 0x057287, 0x303335,
            ][i as usize];
        }
        ansi(color, default)
    }
}

#[derive(Default, Clone, Copy)]
struct Selection {
    anchor: (u16, u16),
    head: (u16, u16),
    dragging: bool,
}
impl Selection {
    fn range(self) -> std::ops::Range<(u16, u16)> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
    fn text(self, s: &vt100::Screen) -> String {
        let r = self.range();
        let (rows, cols) = s.size();
        s.contents_between(
            r.start.0.min(rows - 1),
            r.start.1.min(cols),
            r.end.0.min(rows - 1),
            r.end.1.min(cols),
        )
    }
}

struct TerminalReplies(mpsc::SyncSender<Vec<u8>>);

impl vt100::Callbacks for TerminalReplies {
    fn unhandled_csi(
        &mut self,
        screen: &mut vt100::Screen,
        first: Option<u8>,
        second: Option<u8>,
        params: &[&[u16]],
        cmd: char,
    ) {
        // ConPTY 在显示提示符前会查询光标位置，需通过同一写入队列回复。
        if first.is_none() && second.is_none() && cmd == 'n' && params == [&[6u16][..]] {
            let (row, col) = screen.cursor_position();
            let _ = self
                .0
                .try_send(format!("\x1b[{};{}R", row + 1, col + 1).into_bytes());
        }
    }
}

struct Session {
    name: String,
    initial_directory: Option<String>,
    origin: std::rc::Rc<std::cell::Cell<Point<Pixels>>>,
    selection: Selection,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
    parser: Arc<Mutex<vt100::Parser<TerminalReplies>>>,
    exports: Arc<Mutex<exports::Sample>>,
    write: mpsc::SyncSender<Vec<u8>>,
    dirty: Arc<AtomicBool>,
    done: bool,
}
impl Drop for Session {
    fn drop(&mut self) {
        if !self.done {
            let _ = self.child.kill();
        }
    }
}
fn dimensions(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Powerline 的私用区分隔符并非 UTF-8 解析错误。按 VT 网格绘制，
/// 不改写解析器内容，复制、搜索、选区和光标仍使用远端原文与原列号。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Separator {
    left: bool,
    thin: bool,
}
impl Separator {
    fn parse(text: &str) -> Option<Self> {
        let ch = text.strip_suffix('\u{fe0f}').unwrap_or(text);
        match ch {
            "\u{e0b0}" | "\u{e0b1}" | "\u{e0b2}" | "\u{e0b3}" => Some(Self {
                left: matches!(ch, "\u{e0b2}" | "\u{e0b3}"),
                thin: matches!(ch, "\u{e0b1}" | "\u{e0b3}"),
            }),
            _ => None,
        }
    }

    fn paint(self, ink: Rgba) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let (base, tip) = if self.left {
                    (bounds.right(), bounds.left())
                } else {
                    (bounds.left(), bounds.right())
                };
                let mut path = if self.thin {
                    PathBuilder::stroke(px(1.25))
                } else {
                    PathBuilder::fill()
                };
                path.move_to(point(base, bounds.top()));
                path.line_to(point(tip, bounds.center().y));
                path.line_to(point(base, bounds.bottom()));
                if !self.thin {
                    path.close();
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, ink);
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

// 保持普通文本的等宽度量，其他提示符图标仅在本机存在对应字体时回退。
fn shell_font() -> Font {
    static FALLBACKS: std::sync::OnceLock<FontFallbacks> = std::sync::OnceLock::new();
    let mut face = font(MONO);
    face.fallbacks = Some(
        FALLBACKS
            .get_or_init(|| {
                FontFallbacks::from_fonts(
                    [
                        "Symbols Nerd Font Mono",
                        "CaskaydiaCove Nerd Font Mono",
                        "JetBrainsMono Nerd Font Mono",
                        "Cascadia Mono",
                        "Segoe UI Symbol",
                    ]
                    .map(String::from)
                    .to_vec(),
                )
            })
            .clone(),
    );
    face
}

impl Session {
    fn open(name: String, cmd: CommandBuilder) -> Result<Self, String> {
        let pair = portable_pty::native_pty_system()
            .openpty(dimensions(28, 100))
            .map_err(|e| e.to_string())?;
        // 读写线程只通过解析器锁和有界队列协作，界面线程不阻塞等待网络输出。
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let mut writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let (write, rx) = mpsc::sync_channel::<Vec<u8>>(256);
        let parser = Arc::new(Mutex::new(vt100::Parser::new_with_callbacks(
            28,
            100,
            3000,
            TerminalReplies(write.clone()),
        )));
        let dirty = Arc::new(AtomicBool::new(true));
        let exports = Arc::new(Mutex::new(exports::Sample::default()));
        let sampling = exports.clone();
        let output = parser.clone();
        let pending = dirty.clone();
        thread::spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if let Ok(mut sample) = sampling.lock() {
                    sample.observe(&buf[..n]);
                }
                if let Ok(mut parser) = output.lock() {
                    parser.process(&buf[..n]);
                } else {
                    break;
                }
                pending.store(true, Ordering::Release);
            }
        });
        thread::spawn(move || {
            while let Ok(bytes) = rx.recv() {
                if writer
                    .write_all(&bytes)
                    .and_then(|_| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            name,
            initial_directory: None,
            origin: Default::default(),
            selection: Selection::default(),
            master: pair.master,
            child,
            parser,
            exports,
            write,
            dirty,
            done: false,
        })
    }
    fn tick(&mut self) -> bool {
        if !self.done && matches!(self.child.try_wait(), Ok(Some(_))) {
            self.done = true;
            if let Ok(mut sample) = self.exports.lock() {
                sample.cancel();
            }
            return true;
        }
        let expired = self.exports.lock().is_ok_and(|mut sample| sample.expire());
        self.dirty.swap(false, Ordering::Acquire) || expired
    }
    fn scroll(&self, delta: i32) {
        if let Ok(mut lock) = self.parser.lock() {
            let scr = lock.screen_mut();
            scr.set_scrollback(scr.scrollback().saturating_add_signed(delta as isize));
        }
    }
    fn copy_text(&self) -> Option<String> {
        let parser = self.parser.lock().ok()?;
        let screen = parser.screen();
        Some(if self.selection.range().is_empty() {
            screen.contents()
        } else {
            self.selection.text(screen)
        })
    }

    fn find(&mut self, needle: &str, n: usize) -> usize {
        let Ok(mut parser) = self.parser.lock() else {
            return 0;
        };
        let s = parser.screen_mut();
        let old = s.scrollback();
        let (rows, cols) = s.size();
        let mut matches = Vec::new();
        let mut offset = 0;
        loop {
            s.set_scrollback(offset);
            let actual = s.scrollback();
            let skip = offset - actual;
            for (row, line) in s
                .rows(0, cols)
                .enumerate()
                .take(rows as usize - skip)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
            {
                if line.to_lowercase().contains(needle) {
                    matches.push((actual, row as u16));
                }
            }
            if actual < offset {
                break;
            }
            offset += rows as usize;
        }
        if matches.is_empty() {
            s.set_scrollback(old);
            return 0;
        }
        let (scroll, row) = matches[n % matches.len()];
        s.set_scrollback(scroll);
        self.selection = Selection {
            anchor: (row, 0),
            head: (row, cols),
            dragging: false,
        };
        matches.len()
    }

    fn display(&self, g: Grid, active: bool, composition: &str) -> AnyElement {
        let (rows, cols) = (g.rows, g.cols);
        let resize = self
            .parser
            .lock()
            .is_ok_and(|p| p.screen().size() != (rows, cols));
        // 调整 ConPTY 尺寸可能等待读线程，必须先释放解析器锁，避免互相等待。
        if resize
            && self.master.resize(dimensions(rows, cols)).is_ok()
            && let Ok(mut parser) = self.parser.lock()
        {
            parser.screen_mut().set_size(rows, cols);
        }
        let Ok(parser) = self.parser.lock() else {
            return div().child("终端输出中断").into_any_element();
        };
        let screen = parser.screen();
        let (r, c) = screen.cursor_position();
        let selection = self.selection.range();
        let lines = (0..rows).map(|y| {
            let mut row = div().relative().h(px(g.line)).flex_none().w_full();
            let mut x = 0;
            while x < cols {
                let Some(start) = screen.cell(y, x) else {
                    break;
                };
                let style = (
                    start.fgcolor(),
                    start.bgcolor(),
                    start.inverse(),
                    start.bold(),
                    start.underline(),
                    start.italic(),
                );
                // 同色相邻文本继续合批，分隔符单独占格，以免吞掉后续命令文本。
                let separator = Separator::parse(start.contents());
                let left = x;
                let mut chunk = String::new();
                while x < cols {
                    let Some(cell) = screen.cell(y, x) else {
                        break;
                    };
                    if (
                        cell.fgcolor(),
                        cell.bgcolor(),
                        cell.inverse(),
                        cell.bold(),
                        cell.underline(),
                        cell.italic(),
                    ) != style
                        || (x > left
                            && (cell.is_wide() || Separator::parse(cell.contents()).is_some()))
                    {
                        break;
                    }
                    if !cell.is_wide_continuation() {
                        if cell.has_contents() {
                            chunk.push_str(cell.contents())
                        } else {
                            chunk.push(' ')
                        }
                    }
                    x += 1;
                    if separator.is_some() || cell.is_wide_continuation() {
                        break;
                    }
                }
                let mut fg = g.color(style.0, g.fg());
                let mut bg = g.color(style.1, g.bg());
                if style.2 {
                    std::mem::swap(&mut fg, &mut bg)
                }
                if !chunk.trim().is_empty() || bg != g.bg() {
                    row = row.child(
                        div()
                            .absolute()
                            .left(px(left as f32 * g.cell))
                            .h(px(g.line))
                            .w(px((x - left) as f32 * g.cell))
                            .bg(rgb(bg))
                            .text_color(rgb(fg))
                            .when(style.3, |s| s.font_weight(WEIGHT_BOLD))
                            .when(style.4, |s| s.underline())
                            .when(style.5, |s| s.italic())
                            .whitespace_nowrap()
                            .map(|piece| match separator {
                                Some(shape) => piece.child(shape.paint(rgb(fg))),
                                None => piece.child(chunk),
                            }),
                    );
                }
            }
            if y >= selection.start.0 && y <= selection.end.0 {
                let left = if y == selection.start.0 {
                    selection.start.1
                } else {
                    0
                };
                let right = if y == selection.end.0 {
                    selection.end.1
                } else {
                    cols
                };
                if right > left {
                    row = row.child(
                        div()
                            .absolute()
                            .left(px(g.cell * left as f32))
                            .w(px((right - left) as f32 * g.cell))
                            .h(px(g.line))
                            .bg(rgba(0x4693fa65)),
                    );
                }
            }
            if active && !self.done && y == r && !screen.hide_cursor() && screen.scrollback() == 0 {
                row = row.child(
                    div()
                        .absolute()
                        .left(px(c as f32 * g.cell))
                        .top(px(2.))
                        .h(px(g.line - 4.))
                        .w(px(2.))
                        .bg(rgb(if g.light { 0x19885b } else { 0x86dfbb })),
                );
                if !composition.is_empty() {
                    row = row.child(
                        div()
                            .absolute()
                            .left(px(c as f32 * g.cell))
                            .bg(rgb(g.bg()))
                            .text_color(rgb(g.fg()))
                            .underline()
                            .child(composition.to_string()),
                    )
                }
            }
            row
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .text_size(px(g.font))
            .line_height(px(g.line))
            .font(shell_font())
            .children(lines)
            .into_any_element()
    }
}
fn ansi(color: vt100::Color, default: u32) -> u32 {
    match color {
        vt100::Color::Default => default,
        vt100::Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
        vt100::Color::Idx(i) if i < 16 => [
            0x18191b, 0xff7380, 0x74dfb5, 0xf5c075, 0x889aff, 0xd597ee, 0x65d1ec, 0xdde2f5,
            0x8088aa, 0xff929f, 0x8bf2c3, 0xf9dc9a, 0xaeb8fc, 0xe2bcff, 0x94ecff, 0xffffff,
        ][i as usize],
        vt100::Color::Idx(i) if i >= 232 => u32::from(8 + (i - 232) * 10) * 0x010101,
        vt100::Color::Idx(i) => {
            let n = i - 16;
            let level = |j: u8| if j == 0 { 0 } else { 55 + 40 * j };
            u32::from_be_bytes([0, level(n / 36), level(n / 6 % 6), level(n % 6)])
        }
    }
}

fn bytes_for(key: &Keystroke) -> Option<Vec<u8>> {
    let m = key.modifiers;
    let k = key.key.as_str();
    if m.control && k.len() == 1 && k.as_bytes()[0].is_ascii_alphabetic() {
        return Some(vec![k.as_bytes()[0].to_ascii_uppercase() - 64]);
    }
    let s = match k {
        "enter" => "\r",
        "backspace" => "\x7f",
        "delete" => "\x1b[3~",
        "escape" => "\x1b",
        "tab" if m.shift => "\x1b[Z",
        "tab" => "\t",
        "space" => " ",
        "up" => "\x1b[A",
        "down" => "\x1b[B",
        "right" => "\x1b[C",
        "left" => "\x1b[D",
        "home" => "\x1b[H",
        "end" => "\x1b[F",
        "pageup" => "\x1b[5~",
        "pagedown" => "\x1b[6~",
        "insert" => "\x1b[2~",
        "f1" => "\x1bOP",
        "f2" => "\x1bOQ",
        "f3" => "\x1bOR",
        "f4" => "\x1bOS",
        "f5" => "\x1b[15~",
        "f6" => "\x1b[17~",
        "f7" => "\x1b[18~",
        "f8" => "\x1b[19~",
        "f9" => "\x1b[20~",
        "f10" => "\x1b[21~",
        "f11" => "\x1b[23~",
        "f12" => "\x1b[24~",
        _ => key
            .key_char
            .as_deref()
            .or_else(|| (k.chars().count() == 1).then_some(k))?,
    };
    let mut bytes = s.as_bytes().to_vec();
    if m.alt {
        bytes.insert(0, 27)
    }
    Some(bytes)
}

impl GxboardApp {
    /// 离开主机不销毁 PTY。显式断开时丢弃当前组，由 Session::drop 释放进程。
    pub(super) fn switch_shells(&mut self, next: &str) {
        let studio = &mut self.features.studio;
        studio.terminal.pending_paste = None;
        studio.terminal.hide_exports();
        let previous = std::mem::take(&mut studio.terminal);
        if let Some(id) = self.features.ops.selected_ssh.as_ref()
            && !previous.items.is_empty()
        {
            studio.parked.insert(id.clone(), previous);
        }
        studio.terminal = studio.parked.remove(next).unwrap_or_default();
        studio.terminal.searching = false;
        self.features.forms.terminal_search.clear();
        self.features.forms.terminal_exports_search.clear();
    }

    pub(super) fn has_terminal_tab(&self) -> bool {
        !self.features.studio.terminal.items.is_empty()
    }

    pub(super) fn terminal_visible(&self) -> bool {
        self.route == Route::Ops
            && self.features.ops.tab == ops_ui::SHELL
            && self.features.ops.detail.server_open
            && self
                .features
                .ops
                .selected_ssh
                .as_ref()
                .is_some_and(|id| self.features.ops.detail.sessions.contains(id))
    }

    pub(super) fn ensure_shell(&mut self, cx: &mut Context<Self>) {
        let t = &self.features.studio.terminal;
        if t.items.is_empty() && t.failure.is_empty() {
            self.new_shell(cx)
        } else if !t.items.is_empty() {
            self.watch_shells(cx)
        }
    }

    fn new_shell(&mut self, cx: &mut Context<Self>) {
        if self.terminal_visible() {
            if let Err(error) = self.start_shell(None, cx) {
                self.features.studio.terminal.failure = error;
                cx.notify();
            }
        }
    }

    pub(super) fn open_folder_shell(&mut self, host: &str, path: &str, cx: &mut Context<Self>) {
        let ops = &self.features.ops;
        if self.route != Route::Ops
            || ops.tab != 0
            || ops.selected_ssh.as_deref() != Some(host)
            || !ops.detail.files
            || !ops.detail.sessions.iter().any(|id| id == host)
        {
            self.set_toast("主机已切换或断开，请重新选择目录", cx);
            return;
        }
        match self.start_shell(Some(path), cx) {
            Ok(()) => self.select_ops_app(ops_ui::SHELL, cx),
            Err(error) => self.set_toast(error, cx),
        }
    }

    fn start_shell(
        &mut self,
        directory: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.features.studio.terminal.items.len() >= 8 {
            return Err("已打开 8 个终端，请先关闭一个会话".into());
        }
        let Some(profile) = self
            .state
            .ssh_profiles
            .iter()
            .find(|p| Some(&p.id) == self.features.ops.selected_ssh.as_ref())
        else {
            return Err("请重新选择服务器".into());
        };
        if !self.features.ops.detail.sessions.contains(&profile.id)
            || !(profile.is_local_config() || matches!(profile.kind.as_str(), "" | "ssh"))
        {
            return Err("请先连接 SSH 主机".into());
        }
        let command = match directory {
            Some(path) => crate::remote::folder_console(profile, path)?,
            None => crate::remote::console(profile, false)?,
        };
        // 原样转交 OpenSSH 的参数和 askpass 环境，不经过本地 shell 二次解释。
        let mut cmd = CommandBuilder::new(command.get_program());
        cmd.args(command.get_args());
        for (k, v) in command.get_envs() {
            if let Some(v) = v {
                cmd.env(k, v);
            }
        }
        let sessions = &mut self.features.studio.terminal;
        let name = format!(
            "Shell {}",
            (1..)
                .find(|n| !sessions
                    .items
                    .iter()
                    .any(|s| s.name == format!("Shell {n}")))
                .unwrap()
        );
        let mut session = Session::open(name, cmd)?;
        session.initial_directory = directory.map(str::to_owned);
        sessions.merge();
        sessions.closing = false;
        sessions.pending_paste = None;
        sessions.searching = false;
        sessions.failure.clear();
        sessions.select(sessions.items.len());
        sessions.items.push(session);
        self.features.studio.refocus = true;
        self.watch_shells(cx);
        cx.notify();
        Ok(())
    }

    fn watch_shells(&mut self, cx: &mut Context<Self>) {
        // 停放中的会话仍由读线程更新缓冲区，切回后重新启动当前组的重绘计时器。
        if !self.features.studio.watching_shell {
            self.features.studio.watching_shell = true;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(33))
                        .await;
                    let keep = this
                        .update(cx, |a, cx| {
                            let t = &mut a.features.studio.terminal;
                            if t.items.is_empty() {
                                a.features.studio.watching_shell = false;
                                return false;
                            }
                            let mut dirty = false;
                            for s in &mut t.items {
                                dirty |= s.tick()
                            }
                            if dirty && a.terminal_visible() {
                                cx.notify()
                            }
                            true
                        })
                        .unwrap_or(false);
                    if !keep {
                        break;
                    }
                }
            })
            .detach()
        }
    }
    pub(super) fn toggle_split(&mut self, cx: &mut Context<Self>) {
        let t = &mut self.features.studio.terminal;
        t.hide_exports();
        if t.peer.is_some() {
            t.merge();
        } else if !t.items.is_empty() {
            let left = t.index;
            if t.items.len() == 1 {
                self.new_shell(cx);
            }
            let t = &mut self.features.studio.terminal;
            if t.items.len() > 1 {
                t.peer = Some((left + 1) % t.items.len());
                t.index = left;
                t.right = true;
            }
        }
        cx.notify()
    }

    fn close_terminal(&mut self, i: usize, cx: &mut Context<Self>) {
        let t = &mut self.features.studio.terminal;
        if i >= t.items.len() {
            return;
        }
        t.hide_exports();
        if (!t.closing || i != t.active()) && !t.items[i].done {
            t.select(i);
            t.closing = true;
        } else {
            t.merge();
            t.items.remove(i);
            t.select(
                t.index
                    .saturating_sub(usize::from(t.index >= t.items.len())),
            );
            if t.items.is_empty() {
                self.features.ops.tab = 0;
                self.features.ops.detail.files = true;
                self.show_files(cx);
            }
        }
        cx.notify()
    }

    pub(super) fn zoom_terminal(&mut self, step: i8, cx: &mut Context<Self>) {
        let z = &mut self.features.studio.terminal.zoom;
        *z = if step == 0 {
            0
        } else {
            (*z + step).clamp(-4, 11)
        };
        cx.notify()
    }
    fn find_bar(&mut self, cx: &mut Context<Self>) {
        let t = &mut self.features.studio.terminal;
        t.hide_exports();
        t.searching = !t.searching;
        t.closing = false;
        if t.searching {
            self.features.active_input = Some(state::InputId::TerminalSearch);
        } else {
            self.features.studio.refocus = true;
        }
        cx.notify()
    }

    pub(super) fn find_output(&mut self, cx: &mut Context<Self>) {
        let q = self.features.forms.terminal_search.trim().to_lowercase();
        if q.is_empty() {
            return;
        }
        let t = &mut self.features.studio.terminal;
        let i = t.active();
        if t.last_search == q {
            t.match_index = t.match_index.wrapping_add(1);
        } else {
            t.match_index = 0;
        }
        t.last_search = q.clone();
        if let Some(s) = t.items.get_mut(i) {
            let count = s.find(&q, t.match_index);
            let index = t.match_index;
            self.set_toast(
                if count == 0 {
                    "未找到匹配的输出".into()
                } else {
                    format!("匹配行  {} / {count}", index % count + 1)
                },
                cx,
            )
        }
    }

    pub(super) fn copy_output(&mut self, cx: &mut Context<Self>) {
        let t = &self.features.studio.terminal;
        if let Some(text) = t.items.get(t.active()).and_then(Session::copy_text)
            && !text.is_empty()
        {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.set_toast("已复制终端内容", cx);
        }
    }
    pub(super) fn clear_output(&mut self, cx: &mut Context<Self>) {
        let t = &mut self.features.studio.terminal;
        let i = t.active();
        if let Some(s) = t.items.get_mut(i) {
            s.selection = Selection::default();
            s.scroll(-3000);
            if let Ok(mut parser) = s.parser.lock() {
                let (r, _) = parser.screen().cursor_position();
                let cols = parser.screen().size().1;
                if r > 0 {
                    parser.process(format!("\x1b7\x1b[{r};{cols}H\x1b[1J\x1b8").as_bytes());
                }
            }
        }
        cx.notify();
    }
    fn send_terminal(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let t = &mut self.features.studio.terminal;
        let i = t.active();
        if let Some(s) = t.items.get_mut(i) {
            if s.done {
                self.set_toast("会话已结束，请新建终端", cx);
                return;
            }
            t.closing = false;
            s.selection = Selection::default();
            s.scroll(-3000);
            if s.write.try_send(bytes).is_err() {
                self.set_toast("终端输入繁忙或会话已结束", cx);
            }
        }
    }
    pub(super) fn terminal_keys(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &event.keystroke;
        let m = k.modifiers;
        let key = k.key.as_str();
        if m.control
            && !m.shift
            && !m.alt
            && matches!(
                key,
                "k" | "," | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8"
            )
        {
            return false;
        }
        if self.features.studio.terminal.pending_paste.is_some() {
            if key == "escape" {
                self.features.studio.terminal.pending_paste = None;
                cx.notify();
            }
            return true;
        }
        if self.features.studio.terminal.exports_open
            && key == "escape"
            && !self.focus_handle.is_focused(window)
        {
            self.close_exports(cx);
            return true;
        }
        if m.control && key == "f" {
            self.find_bar(cx);
            return true;
        }
        let t = &self.features.studio.terminal;
        if t.searching {
            if key == "escape" {
                self.find_bar(cx);
                return true;
            }
            return false;
        }
        if !self.focus_handle.is_focused(window) {
            return false;
        }
        if m.control && m.shift && key == "t" {
            self.new_shell(cx);
            return true;
        }
        let i = t.active();
        let Some(s) = t.items.get(i) else {
            return false;
        };
        if t.closing && key == "escape" {
            self.features.studio.terminal.closing = false;
            return true;
        }
        if m.shift && matches!(key, "pageup" | "pagedown") {
            s.scroll(if key == "pageup" { 15 } else { -15 });
            return true;
        }
        if m.control {
            match key {
                "c" if m.shift || !s.selection.range().is_empty() => {
                    self.copy_output(cx);
                    return true;
                }
                "w" if m.shift => {
                    self.close_terminal(i, cx);
                    return true;
                }
                "d" if m.shift => {
                    self.toggle_split(cx);
                    return true;
                }
                "l" => {
                    self.clear_output(cx);
                    return true;
                }
                "tab" => {
                    let next = if m.shift {
                        i + t.items.len() - 1
                    } else {
                        i + 1
                    } % t.items.len();
                    self.features.studio.terminal.select(next);
                    return true;
                }
                "=" | "+" | "-" | "0" => {
                    self.zoom_terminal(
                        match key {
                            "-" => -1,
                            "0" => 0,
                            _ => 1,
                        },
                        cx,
                    );
                    return true;
                }
                "v" => {
                    let Some(txt) = cx.read_from_clipboard().and_then(|c| c.text()) else {
                        return true;
                    };
                    if txt.len() > 8192
                        || txt
                            .chars()
                            .any(|c| c.is_control() && !matches!(c, '\r' | '\n'))
                    {
                        self.set_toast("粘贴内容包含控制符或超过 8 KB", cx);
                    } else if txt.contains(['\r', '\n']) {
                        self.features.studio.terminal.pending_paste =
                            Some(txt.replace("\r\n", "\n").replace('\r', "\n"));
                        cx.notify();
                    } else {
                        self.send_terminal(txt.into_bytes(), cx);
                    }
                    return true;
                }
                _ => {}
            }
        }
        if !m.control
            && !m.alt
            && key != "space"
            && (key.chars().count() == 1
                || k.key_char
                    .as_ref()
                    .is_some_and(|c| !c.chars().any(char::is_control)))
        {
            return false;
        }
        if let Some(mut bytes) = bytes_for(k) {
            if matches!(key, "up" | "down" | "left" | "right" | "home" | "end")
                && s.parser
                    .lock()
                    .is_ok_and(|p| p.screen().application_cursor())
                && bytes.len() == 3
            {
                bytes[1] = b'O';
            }
            self.send_terminal(bytes, cx);
            return true;
        }
        false
    }
    fn terminal_pane(&self, i: usize, g: Grid, cx: &mut Context<Self>) -> AnyElement {
        let t = &self.features.studio.terminal;
        let active = i == t.active();
        let s = &t.items[i];
        let origin = s.origin.clone();
        let input = active
            && t.pending_paste.is_none()
            && !t.searching
            && !self.features.studio.palette
            && !self.nav_locked();
        let focus = self.focus_handle.clone();
        let app = cx.entity();

        let last_size = t.pane_size;
        div()
            .id(("terminal-pane", i))
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .bg(rgb(g.bg()))
            .border_1()
            .border_color(if active && t.peer.is_some() {
                // 亮绿边线与光标指向同一输入目标，色阶按终端底色选择。
                rgb(if g.light { 0x19885b } else { 0x56cfa5 })
            } else {
                transparent()
            })
            .overflow_hidden()
            .p(px(14.))
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |a, e: &MouseDownEvent, w, cx| {
                    let t = &mut a.features.studio.terminal;
                    t.select(i);
                    if let Some(s) = t.items.get_mut(i) {
                        let p = g.locate(s.origin.get(), e.position);
                        s.selection = if e.click_count >= 2 {
                            Selection {
                                anchor: (p.0, 0),
                                head: (p.0, g.cols),
                                dragging: false,
                            }
                        } else {
                            Selection {
                                anchor: p,
                                head: p,
                                dragging: true,
                            }
                        };
                    }
                    w.focus(&a.focus_handle, cx);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |a, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left)
                    && let Some(s) = a.features.studio.terminal.items.get_mut(i)
                    && s.selection.dragging
                {
                    s.selection.head = g.locate(s.origin.get(), e.position);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |a, _, _, _| {
                    if let Some(s) = a.features.studio.terminal.items.get_mut(i) {
                        s.selection.dragging = false;
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |a, _, _, _| {
                    if let Some(s) = a.features.studio.terminal.items.get_mut(i) {
                        s.selection.dragging = false;
                    }
                }),
            )
            .on_scroll(cx.listener(move |a, e: &ScrollEvent, _, cx| {
                let up = e.delta.pixel_delta(px(g.line)).y > px(0.);
                if e.modifiers.control {
                    a.zoom_terminal(if up { 1 } else { -1 }, cx);
                } else if let Some(s) = a.features.studio.terminal.items.get_mut(i) {
                    s.selection = Selection::default();
                    s.scroll(if up { 3 } else { -3 });
                    cx.notify()
                }
            }))
            .child(
                div()
                    .relative()
                    .size_full()
                    .child(s.display(g, active, &t.composing))
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, _, w, cx| {
                                origin.set(bounds.origin);
                                if active && bounds.size != last_size {
                                    let owner = app.clone();
                                    cx.defer(move |cx| {
                                        owner.update(cx, |a, cx| {
                                            a.features.studio.terminal.pane_size = bounds.size;
                                            cx.notify();
                                        })
                                    });
                                }
                                if input {
                                    w.handle_input(
                                        &focus,
                                        ElementInputHandler::new(bounds, app),
                                        cx,
                                    );
                                }
                            },
                        )
                        .absolute()
                        .inset_0(),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn terminal_view(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        use gpui_component::{button::ButtonVariants, menu::DropdownMenu, tab::Tab};
        let t = &self.features.studio.terminal;
        let light = t.light;
        let active = t.active();
        let font_size = 15. + t.zoom as f32;
        let font_id = window.text_system().resolve_font(&shell_font());
        let cell = window
            .text_system()
            .ch_advance(font_id, px(font_size))
            .map(|v| v.as_f32())
            .unwrap_or(font_size * 0.55)
            .max(4.);
        let line = (font_size * 1.5).round();
        let w = (window.viewport_size().width.as_f32()
            - self.rail_width(window))
            / if t.peer.is_some() { 2. } else { 1. };
        let stack_exports = t.peer.is_some() || w < 850.;
        // 首帧以工作区估算，后续根据活动窗格实测边界同步 PTY 行列。
        let h = self.frame(window).height
            - 48.
            - 33.
            - if t.closing { 44. } else { 0. }
            - if t.searching { 44. } else { 0. }
            - if t.failure.is_empty() { 0. } else { 28. };

        let (w, h) = if t.pane_size.width > px(0.) {
            (
                t.pane_size.width.as_f32() + 30.,
                t.pane_size.height.as_f32() + 30.,
            )
        } else {
            (w, h)
        };
        let g = Grid {
            rows: ((h - 31.) / line).clamp(4., 180.) as u16,
            cols: ((w - 31.) / cell).clamp(15., 500.) as u16,
            font: font_size,
            cell,
            line,
            light,
        };
        let text = rgb(g.fg());
        // 终端主题仅控制字符网格。导航、搜索和状态条始终跟随应用外观，避免切换终端配色后文字失去对比。
        let muted = fg_muted();
        let bar = rail_color();
        let rule = border();
        let control = move |id: &'static str, icon: &'static str, tip: &'static str| {
            command_button(id, false)
                .ghost()
                .flex_none()
                .min_w(px(32.))
                .px(px(6.))
                .gap(px(5.))
                .accessibility_label(tip)
                .tooltip(tip)
                .child(kit_icon(icon, 17., fg_secondary()))
                .when(w >= 864. || id == "ps-add", |b| {
                    b.child(match id {
                        "ps-add" => "新建",
                        "shell-env" => "环境变量",
                        "find-output" => "查找",
                        "split-terminal" => {
                            if t.peer.is_none() {
                                "分屏"
                            } else {
                                "合并"
                            }
                        }
                        "copy-terminal" => "复制",
                        "clear-terminal" => "清屏",
                        _ => "配色",
                    })
                })
        };
        let items = t
            .items
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let label = if let Some(path) = &s.initial_directory {
                    let folder = path.rsplit('/').find(|s| !s.is_empty()).unwrap_or("/");
                    format!(
                        "{} · {}",
                        s.name,
                        folder.chars().take(20).collect::<String>()
                    )
                } else {
                    s.name.clone()
                };
                Tab::new()
                    .label(label.clone())
                    .prefix(kit_icon(
                        if s.done { "circle-stop" } else { "terminal" },
                        15.,
                        fg_secondary(),
                    ))
                    .suffix(
                        super::studio::mini(("close-pty", i), "x", "关闭会话")
                            .size(px(26.))
                            .tooltip(format!("关闭 {label}"))
                            .on_click(cx.listener(move |a, _, _, cx| {
                                cx.stop_propagation();
                                a.close_terminal(i, cx)
                            })),
                    )
            })
            .collect::<Vec<_>>();
        let tabs = ws::session_slot()
            .px(px(6.))
            .when(!t.items.is_empty(), |el| {
                el.child(super::session_tabs(
                    "shell-tabs",
                    active,
                    items,
                    cx,
                    |a, i, w, cx| {
                        a.features.studio.terminal.select(i);
                        w.focus(&a.focus_handle, cx);
                    },
                ))
            });
        let current = t.items.get(active);
        let target = current.map(|s| s.exports.clone());
        let host = self.features.ops.selected_ssh.clone();
        let owner = cx.weak_entity();
        // 行列计算依赖工具栏的 48 px 高度，不能随按钮文字折行。
        let controls = ws::sessions()
            .h(px(48.))
            .pl(px(4.))
            .text_color(fg_color())
            .gap(px(3.))
            .child(tabs)
            .child(
                control("ps-add", "plus", "新建 Shell  Ctrl+Shift+T")
                    .on_click(cx.listener(|a, _, _, cx| a.new_shell(cx))),
            )
            .child(div().w(px(1.)).h(px(16.)).mx(px(6.)).bg(rule))
            .child(
                control("find-output", "search", "查找输出  Ctrl+F")
                    .on_click(cx.listener(|a, _, _, cx| a.find_bar(cx))),
            )
            .child(
                control(
                    "split-terminal",
                    if t.peer.is_none() {
                        "columns-2"
                    } else {
                        "panel-right-close"
                    },
                    "分屏或合并  Ctrl+Shift+D",
                )
                .on_click(cx.listener(|a, _, _, cx| a.toggle_split(cx))),
            )
            .child(
                control("shell-env", "variable", "环境变量 · 当前 Shell 或主机")
                    .child(kit_icon("chevron-down", 13., fg_secondary()))
                    .dropdown_menu(move |mut menu, _, _| {
                        menu = menu.min_w(px(254.)).accessibility_label("选择环境变量来源");
                        if let Some(target) = target.clone() {
                            menu = menu.item(menus::command(
                                &owner,
                                "terminal",
                                "查看此会话的导出变量",
                                move |a, cx| a.open_exports(&target, cx),
                            ));
                        }
                        let host = host.clone();
                        menu.item(menus::command(
                            &owner,
                            "server",
                            "主机环境变量 · 新 SSH 会话",
                            move |a, cx| {
                                if a.terminal_visible() && a.features.ops.selected_ssh == host {
                                    a.select_ops_app(ops_ui::ENV, cx);
                                }
                            },
                        ))
                    }),
            )
            .child(
                control("copy-terminal", "copy", "复制选区或屏幕  Ctrl+Shift+C")
                    .on_click(cx.listener(|a, _, _, cx| a.copy_output(cx))),
            )
            .child(
                control("clear-terminal", "eraser", "清除当前行之前的输出  Ctrl+L")
                    .on_click(cx.listener(|a, _, _, cx| a.clear_output(cx))),
            )
            .child(
                control(
                    "terminal-skin",
                    if light { "moon" } else { "sun" },
                    "切换终端配色",
                )
                .on_click(cx.listener(|a, _, _, cx| {
                    a.features.studio.terminal.light = !a.features.studio.terminal.light;
                    cx.notify()
                })),
            );
        let mut panes = div().flex().flex_1().min_h_0().min_w_0();
        if current.is_some() {
            panes = panes.child(self.terminal_pane(t.index, g, cx));
            if let Some(peer) = t.peer {
                panes = panes.child(self.terminal_pane(peer, g, cx));
            }
        } else {
            panes = panes
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .bg(surface_color())
                .child(ws::empty(
                    &crate::ui::art::STATION,
                    "还没有打开的会话",
                    "为当前服务器新建 SSH 会话",
                ))
                .child(
                    self.icon_action("start-ps", "plus", "新建 Shell", true, cx, |a, cx| {
                        a.new_shell(cx)
                    }),
                );
        }
        let scroll = current
            .and_then(|s| s.parser.lock().ok().map(|p| p.screen().scrollback()))
            .unwrap_or_default();
        div()
            .size_full()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .text_size(px(13.))
            .bg(rgb(g.bg()))
            .text_color(text)
            .child(controls)
            .when(!t.failure.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .h(px(28.))
                        .px_3()
                        .truncate()
                        .text_color(rgb(if light { 0xac2119 } else { 0xffaaa3 }))
                        .child(t.failure.clone()),
                )
            })
            .when_some(t.pending_paste.as_ref(), |el, text| {
                el.child(
                    div()
                        .flex_none()
                        .bg(surface_color())
                        .text_color(fg_color())
                        .p(px(8.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(format!(
                                    "粘贴 {} 行，换行可能执行命令",
                                    text.split('\n').count()
                                ))
                                .child(self.icon_action(
                                    "paste-no",
                                    "x",
                                    "取消",
                                    false,
                                    cx,
                                    |a, cx| {
                                        a.features.studio.terminal.pending_paste = None;
                                        cx.notify()
                                    },
                                ))
                                .child(self.icon_action(
                                    "paste-yes",
                                    "clipboard-paste",
                                    "确认粘贴",
                                    true,
                                    cx,
                                    |a, cx| {
                                        if let Some(text) =
                                            a.features.studio.terminal.pending_paste.take()
                                        {
                                            a.send_terminal(
                                                text.replace('\n', "\r").into_bytes(),
                                                cx,
                                            );
                                        }
                                        cx.notify();
                                    },
                                )),
                        )
                        .child(
                            div()
                                .id("paste-preview")
                                .max_h(px(90.))
                                .overflow_y_scroll()
                                .font_family(MONO)
                                .child(text.clone()),
                        ),
                )
            })
            .when(t.closing, |el| {
                el.child(
                    div()
                        .flex()
                        .h(px(44.))
                        .items_center()
                        .px(px(16.))
                        .gap(px(12.))
                        .bg(bar)
                        .text_color(fg_color())
                        .child(div().flex_1().min_w_0().truncate().child(format!(
                                "结束「{}」及其正在运行的程序？",
                                current
                                    .map(|s| if active == 0 {
                                        s.name.clone()
                                    } else {
                                        format!("{} {}", s.name, active + 1)
                                    })
                                    .unwrap_or_default()
                            )))
                        .child(self.icon_action(
                            "stop-pty",
                            "circle-stop",
                            "确认结束",
                            false,
                            cx,
                            move |a, cx| a.close_terminal(active, cx),
                        ))
                        .child(self.icon_action(
                            "cancel-pty",
                            "x",
                            "取消",
                            false,
                            cx,
                            |a, cx| {
                                a.features.studio.terminal.closing = false;
                                cx.notify()
                            },
                        )),
                )
            })
            .when(t.searching, |el| {
                el.child(
                    ws::toolbar()
                        .h(px(44.))
                        .bg(surface_color())
                        .text_color(fg_color())
                        .child(div().w(px(310.)).child(self.input_box(
                            state::InputId::TerminalSearch,
                            "查找输出，按 Enter 跳到下一个匹配行",
                            cx,
                        )))
                        .child(self.icon_action(
                            "next-match",
                            "arrow-down",
                            "下一个",
                            false,
                            cx,
                            Self::find_output,
                        ))
                        .child(
                            super::studio::mini("end-find", "x", "关闭查找")
                                .on_click(cx.listener(|a, _, _, cx| a.find_bar(cx))),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .w_full()
                    .when(stack_exports, |s| s.flex_col())
                    .child(panes)
                    .when_some(current.filter(|_| t.exports_open), |s, session| {
                        s.child(self.export_panel(session, stack_exports, cx))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(33.))
                    .flex_none()
                    .px(px(14.))
                    .gap(px(10.))
                    .border_t_1()
                    .border_color(rule)
                    .bg(bar)
                    .text_color(muted)
                    .text_size(px(12.))
                    .child(div().size(px(7.)).rounded_full().bg(
                        if current.is_some_and(|s| !s.done) {
                            success_color()
                        } else {
                            muted
                        },
                    ))
                    .child(current.map_or("无会话".to_owned(), |s| {
                        if s.done {
                            "会话已结束".into()
                        } else {
                            s.name.clone()
                        }
                    }))
                    .child(format!("{} × {}    ·    UTF-8", g.cols, g.rows))
                    .when(scroll > 0, |el| {
                        el.child(
                            command_button("tail-terminal", false)
                                .icon(
                                    gpui_component::Icon::default()
                                        .path("icons/arrow-down-to-line.svg"),
                                )
                                .ghost()
                                .text_color(fg_color())
                                .label(format!("已上滚 {scroll} 行 · 返回底部"))
                                .on_click(cx.listener(move |a, _, _, cx| {
                                    if let Some(s) = a.features.studio.terminal.items.get(active) {
                                        s.scroll(-3000);
                                    }
                                    cx.notify()
                                })),
                        )
                    })
                    .child(div().flex_1())
                    .when(g.cols > 91 && scroll == 0, |el| {
                        el.child("Ctrl + Shift + C  复制    Ctrl + V  粘贴")
                    })
                    .when(current.is_some_and(|s| s.done), |el| {
                        el.child(self.icon_action(
                            "restart-shell",
                            "plug",
                            "重新连接",
                            false,
                            cx,
                            |a, cx| a.new_shell(cx),
                        ))
                    })
                    .child(
                        // 缩放只调整网格字号，状态栏控件保持固定尺寸与全局配色。
                        super::studio::mini("font-less", "minus", "缩小")
                            .size(px(28.))
                            .on_click(cx.listener(|a, _, _, cx| a.zoom_terminal(-1, cx))),
                    )
                    .child(
                        command_button("font-reset", false)
                            .icon(gpui_component::Icon::default().path("icons/type.svg"))
                            .ghost()
                            .h(px(28.))
                            .text_color(fg_color())
                            .tooltip("恢复默认字号")
                            .label(format!("{font_size} px"))
                            .on_click(cx.listener(|a, _, _, cx| a.zoom_terminal(0, cx))),
                    )
                    .child(
                        super::studio::mini("font-more", "plus", "放大")
                            .size(px(28.))
                            .on_click(cx.listener(|a, _, _, cx| a.zoom_terminal(1, cx))),
                    ),
            )
            .into_any_element()
    }
}

use std::ops::Range;
impl EntityInputHandler for GxboardApp {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let input = self
            .features
            .studio
            .terminal
            .composing
            .encode_utf16()
            .collect::<Vec<_>>();
        Some(String::from_utf16_lossy(input.get(range)?))
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self
            .features
            .studio
            .terminal
            .composing
            .encode_utf16()
            .count();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let end = self
            .features
            .studio
            .terminal
            .composing
            .encode_utf16()
            .count();
        (end > 0).then_some(0..end)
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.features.studio.terminal.composing.clear();
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.features.studio.terminal.composing.clear();
        if self.terminal_visible()
            && self.features.studio.terminal.pending_paste.is_none()
            && !self.features.studio.terminal.searching
            && !self.features.studio.palette
            && !self.nav_locked()
            && !text.is_empty()
            && text.len() <= 8192
            && !text.chars().any(char::is_control)
        {
            self.send_terminal(text.as_bytes().to_vec(), cx)
        }
        cx.notify()
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.features.studio.terminal.composing = text.into();
        cx.notify()
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let t = &self.features.studio.terminal;
        let p = t.items.get(t.active())?.parser.lock().ok()?;
        let (y, x) = p.screen().cursor_position();
        let (rows, cols) = p.screen().size();
        let w = bounds.size.width / cols as f32;
        let h = bounds.size.height / rows as f32;
        Some(Bounds::new(
            bounds.origin + point(w * x as f32, h * y as f32),
            size(w, h),
        ))
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
#[cfg(test)]
mod tests {
    use super::{Keystroke, ansi, bytes_for};
    #[test]
    fn powerline_prompt_preserves_cells_and_original_text() {
        // 模拟 UTF-8 在网络包中被截断，校验终端列号和复制所用的原始字符。
        let prompt = "a\u{e0b0} ~ \u{e0b1}\u{e0b2}\u{e0b3}";
        let mut parser = vt100::Parser::new(2, 24, 0);
        for byte in prompt.as_bytes() {
            parser.process(&[*byte]);
        }
        let screen = parser.screen();
        assert_eq!(screen.contents(), prompt);
        assert_eq!(screen.cursor_position(), (0, 8));
        for (col, left, thin) in [
            (1, false, false),
            (5, false, true),
            (6, true, false),
            (7, true, true),
        ] {
            let cell = screen.cell(0, col).unwrap();
            assert_eq!(
                super::Separator::parse(cell.contents()),
                Some(super::Separator { left, thin })
            );
        }
        assert!(super::Separator::parse("~").is_none());
    }

    #[test]
    fn selection_preserves_wide_glyphs_and_reverse_drag() {
        let mut p = vt100::Parser::new(6, 18, 10);
        p.process("AB中文CD".as_bytes());
        let sel = super::Selection {
            anchor: (0, 6),
            head: (0, 2),
            dragging: false,
        };
        assert_eq!(sel.text(p.screen()), "中文");
        assert_eq!(
            super::bytes_for(&Keystroke::parse("space").unwrap()),
            Some(vec![32])
        );
    }

    #[cfg(windows)]
    #[test]
    fn shell_session_accepts_input_and_supports_search() {
        let mut cmd = super::CommandBuilder::new("cmd.exe");
        cmd.args(["/D", "/Q"]);
        cmd.env("GXBOARD_QA_ID", "GXBOARD_NATIVE_06");
        let mut session = super::Session::open("qa".into(), cmd).unwrap();
        session
            .write
            .send(b"echo %GXBOARD_QA_ID%\r".to_vec())
            .unwrap();
        for _ in 0..120 {
            if session
                .parser
                .lock()
                .unwrap()
                .screen()
                .contents()
                .contains("GXBOARD_NATIVE_06")
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        assert!(session.find("gxboard_native_06", 0) > 0);
        assert!(session.copy_text().unwrap().contains("GXBOARD_NATIVE_06"));
    }

    #[test]
    fn startup_replies_even_if_split_between_reads() {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut t = vt100::Parser::new_with_callbacks(24, 80, 0, super::TerminalReplies(tx));
        t.process(b"\x1b[6");
        t.process(b"n");
        assert_eq!(rx.try_recv().unwrap(), b"\x1b[1;1R");
    }

    #[test]
    fn virtual_screen_colors_and_keys() {
        let mut term = vt100::Parser::new(4, 80, 16);
        term.process(b"\x1b[31mOK\r\n\x1b[0m123");
        assert_eq!(term.screen().contents(), "OK\n123");
        assert_eq!(
            ansi(term.screen().cell(0, 0).unwrap().fgcolor(), 0),
            0xff7380
        );
        assert_eq!(
            bytes_for(&Keystroke::parse("ctrl-c").unwrap()),
            Some(vec![3])
        );
    }
}
