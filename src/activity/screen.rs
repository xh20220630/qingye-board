use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{
        GA_ROOT, GetAncestor, GetSystemMetrics, GetWindowRect, SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WindowFromPoint,
    },
};

const WIDTH: usize = 64;
const HEIGHT: usize = 36;
const PIXELS: usize = WIDTH * HEIGHT;
type Light = [u8; PIXELS];

// 直接在 GDI 内缩小前台可见区域。像素缓冲只活到本次比较，不经过编码、文件或消息通道。
fn sample<T>(hwnd: HWND, detail: bool, consume: impl FnOnce(i32, i32, &[u8]) -> T) -> Option<T> {
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return None;
        }
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let x = rect.left.max(left);
        let y = rect.top.max(top);
        let width = rect.right.min(left + GetSystemMetrics(SM_CXVIRTUALSCREEN)) - x;
        let height = rect.bottom.min(top + GetSystemMetrics(SM_CYVIRTUALSCREEN)) - y;
        if width < WIDTH as i32 || height < HEIGHT as i32 {
            return None;
        }
        let (x, y, width, height, cols, rows) = if detail {
            // 排除顶部标签、底部输入区域及窗口边缘。大窗口按比例缩小，限制单帧内存。
            let (dx, dy) = (width / 25, height / 8);
            let (w, h) = (width - 2 * dx, height - 2 * dy);
            // 识别前检查正文区域是否被其他顶层窗口遮挡，避免把浮窗文字归给前台应用。
            for row in 0..=4 {
                for col in 0..=6 {
                    let pt = POINT {
                        x: x + dx + col * (w - 1) / 6,
                        y: y + dy + row * (h - 1) / 4,
                    };
                    if GetAncestor(WindowFromPoint(pt), GA_ROOT) != hwnd {
                        return None;
                    }
                }
            }
            let ratio = (1600.0 / w as f32).min(1000.0 / h as f32).min(1.0);
            (
                x + dx,
                y + dy,
                w,
                h,
                (w as f32 * ratio) as i32,
                (h as f32 * ratio) as i32,
            )
        } else {
            (x, y, width, height, WIDTH as i32, HEIGHT as i32)
        };
        let source = GetDC(null_mut());
        if source.is_null() {
            return None;
        }
        let dest = CreateCompatibleDC(source);
        if dest.is_null() {
            ReleaseDC(null_mut(), source);
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: cols,
                biHeight: -rows,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(source, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut result = None;
        if !bitmap.is_null() {
            let old = SelectObject(dest, bitmap);
            if !old.is_null() {
                SetStretchBltMode(dest, if detail { HALFTONE } else { COLORONCOLOR });
                if detail {
                    SetBrushOrgEx(dest, 0, 0, null_mut());
                }
                if !bits.is_null()
                    && StretchBlt(dest, 0, 0, cols, rows, source, x, y, width, height, SRCCOPY) != 0
                    && GdiFlush() != 0
                {
                    let bytes =
                        std::slice::from_raw_parts(bits.cast::<u8>(), (cols * rows * 4) as usize);
                    result = Some(consume(cols, rows, bytes));
                }
                SelectObject(dest, old);
            }
            DeleteObject(bitmap);
        }
        DeleteDC(dest);
        ReleaseDC(null_mut(), source);
        result
    }
}

pub(super) fn key_frame(hwnd: HWND) -> Option<(i32, i32, Vec<u8>)> {
    sample(hwnd, true, |w, h, bytes| (w, h, bytes.to_vec()))
}

fn brightness(hwnd: HWND) -> Option<Light> {
    sample(hwnd, false, |_, _, bytes| {
        let mut light = [0; PIXELS];
        for (pixel, bgra) in light.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *pixel = ((bgra[0] as u16 + 2 * bgra[1] as u16 + bgra[2] as u16) / 4) as u8;
        }
        light
    })
}

fn difference(a: &Light, b: &Light) -> usize {
    a.iter()
        .zip(b)
        .filter(|(x, y)| x.abs_diff(**y) > 30)
        .count()
}

#[derive(Default)]
pub(super) struct Scene {
    base: Option<Light>,
    previous: Option<Light>,
}

impl Scene {
    pub fn observe(&mut self, hwnd: HWND) -> Option<bool> {
        Some(self.changed(brightness(hwnd)?))
    }

    // 连续运动不触发重识别。新画面要和基线有明显差异，同时已连续两次接近。
    fn changed(&mut self, frame: Light) -> bool {
        let stable = self
            .previous
            .as_ref()
            .is_some_and(|prev| difference(prev, &frame) < PIXELS / 25);
        let changed = stable
            && self
                .base
                .as_ref()
                .is_some_and(|base| difference(base, &frame) > PIXELS / 6);
        if changed || self.base.is_none() {
            self.base = Some(frame);
        }
        self.previous = Some(frame);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_motion_and_small_deltas_until_a_different_scene_settles() {
        let mut scene = Scene::default();
        for color in [0, 2, 4, 255, 0, 255, 0, 40, 155] {
            assert!(!scene.changed([color; PIXELS]));
        }
        assert!(scene.changed([156; PIXELS]));
        let mut frame = [156; PIXELS];
        frame[3..44].fill(240);
        assert!(!scene.changed(frame));
        assert!(!scene.changed(frame));
    }
}
