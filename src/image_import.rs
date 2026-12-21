use std::{
    fs::File,
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
};
use windows_sys::Win32::UI::Controls::Dialogs::*;

const LIMIT: u64 = 32 * 1024 * 1024;
const PICK: &str = "--gx-choose-image";

pub fn picker_mode() -> bool {
    if std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new(PICK)) {
        return false;
    }
    let filter: Vec<u16> =
        "图片文件\0*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp;*.ico\0所有文件\0*.*\0\0"
            .encode_utf16()
            .collect();
    let mut path = vec![0u16; 32768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        lpstrFilter: filter.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | OFN_HIDEREADONLY,
        ..Default::default()
    };
    // Both UTF-16 buffers outlive the synchronous dialog.
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        let code = unsafe { CommDlgExtendedError() };
        if code != 0 {
            std::process::exit(code as i32)
        }
        return true;
    }
    let end = path.iter().position(|n| *n == 0).unwrap_or(path.len());
    let Ok(s) = String::from_utf16(&path[..end]) else {
        std::process::exit(2)
    };
    if std::io::stdout().write_all(s.as_bytes()).is_err() {
        std::process::exit(3)
    }
    true
}
pub fn choose() -> Result<Option<String>, String> {
    // Shell extensions and input methods can fault inside a native dialog.
    let out = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .arg(PICK)
        .creation_flags(0x08000000)
        .output()
        .map_err(|e| format!("无法打开图片选择器 · {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "图片选择器意外结束（{}）。可以重试或直接粘贴文件路径。",
            out.status
        ));
    }
    if out.stdout.is_empty() {
        return Ok(None);
    }
    let value = String::from_utf8(out.stdout).map_err(|_| "无法读取路径，请直接粘贴图片路径")?;
    if !Path::new(&value).is_absolute() {
        return Err("请选择本地图片".into());
    }
    Ok(Some(value))
}
pub fn read(path: &str) -> Result<(Vec<u8>, image::ImageFormat), String> {
    let path = path.trim().trim_matches('"');
    let file = File::open(path).map_err(|e| format!("无法打开图片，请检查路径和读取权限。{e}"))?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("需要选择图片文件，不能选择文件夹".into());
    }
    let limit = "文件超过 32 MiB，请压缩后重试";
    if metadata.len() > LIMIT {
        return Err(limit.into());
    }
    let mut bytes = vec![];
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err(limit.into());
    }
    let format = image::guess_format(&bytes)
        .map_err(|_| "无法识别图片，请选择 PNG、JPEG、WebP 等有效图片")?;
    let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format)
        .into_dimensions()
        .map_err(|_| "无法读取图片尺寸，请检查文件是否损坏或转换为 PNG")?;
    if width == 0 || height == 0 {
        return Err("图片尺寸无效".into());
    }
    Ok((bytes, format))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_truncated_and_oversized_input_is_recoverable() {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        let name = f.path().to_string_lossy().into_owned();
        assert!(read(&name).is_err());
        f.write_all(b"\x89PNG\r\n\x1a\n").unwrap();
        assert!(read(&name).is_err());
        f.as_file().set_len(LIMIT + 1).unwrap();
        assert!(read(&name).unwrap_err().contains("32 MiB"));
        image::RgbImage::new(1, 1)
            .save_with_format(f.path(), image::ImageFormat::Png)
            .unwrap();
        assert_eq!(
            read(&format!("\"{name}\"")).unwrap().1,
            image::ImageFormat::Png
        );
    }
}
