use crate::rtp::{Format, Frame};
use anyhow::{Result, ensure};
use std::{ffi::c_void, ptr};

unsafe extern "C" {
    fn cast_new(hwnd: isize, out: *mut *mut c_void) -> i32;
    fn cast_configure(player: *mut c_void, w: u32, h: u32, fps: u32) -> i32;
    fn cast_frame(
        player: *mut c_void,
        bytes: *const u8,
        len: u32,
        time: i64,
        duration: i64,
        show: i32,
        options: u32,
        sizes: *mut u32,
    ) -> i32;
    fn cast_gpu_us(player: *mut c_void, fast: *mut u32) -> u32;
    fn cast_close(player: *mut c_void);
}

struct Player(*mut c_void);
impl Drop for Player {
    fn drop(&mut self) {
        unsafe { cast_close(self.0) }
    }
}

pub struct Video {
    pub options: u32,
    pub sizes: [u32; 4],
    player: Player,
    format: Option<Format>,
    stamp: u32,
    elapsed: i64,
}

impl Video {
    pub fn new(hwnd: isize) -> Result<Self> {
        let mut raw = ptr::null_mut();
        let ret = unsafe { cast_new(hwnd, &mut raw) };
        ensure!(
            ret >= 0,
            "无法启动 D3D11 视频设备，请检查显卡驱动和媒体组件（{ret:08X}）"
        );
        Ok(Self {
            options: 1,
            sizes: [0; 4],
            player: Player(raw),
            format: None,
            stamp: 0,
            elapsed: 0,
        })
    }
    pub fn gpu(&self) -> (u32, bool) {
        let mut fast = 0;
        let us = unsafe { cast_gpu_us(self.player.0, &mut fast) };
        (us, fast != 0)
    }

    pub fn refresh(&mut self) -> Result<bool> {
        let ret = unsafe {
            cast_frame(
                self.player.0,
                ptr::null(),
                0,
                0,
                0,
                0,
                self.options,
                self.sizes.as_mut_ptr(),
            )
        };
        ensure!(ret >= 0, "重绘投屏画面失败（{ret:08X}）");
        Ok(ret == 0)
    }
    pub fn push(&mut self, frame: Frame, show: bool) -> Result<bool> {
        let f = frame.format;
        if self.format != Some(f) {
            ensure!(frame.key, "等待完整关键帧");
            let ret = unsafe { cast_configure(self.player.0, f.w, f.h, f.fps) };
            ensure!(
                ret >= 0,
                "无法启动 D3D11 硬件解码，请检查显卡驱动和媒体组件（{ret:08X}）"
            );
            self.format = Some(f);
            self.stamp = frame.stamp;
            self.elapsed = 0;
        }
        self.elapsed += frame.stamp.wrapping_sub(self.stamp) as i64 * 1000 / 9;
        self.stamp = frame.stamp;
        let ret = unsafe {
            cast_frame(
                self.player.0,
                frame.data.as_ptr(),
                frame.data.len() as u32,
                self.elapsed,
                10_000_000 / f.fps as i64,
                i32::from(show),
                self.options,
                self.sizes.as_mut_ptr(),
            )
        };
        ensure!(
            ret >= 0,
            "H.264 解码或显示失败（{ret:08X}），请尝试降低画质重新投屏"
        );
        Ok(ret == 0)
    }
}
