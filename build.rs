use resvg::{tiny_skia, usvg};
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/studio/glyph.svg");
    println!("cargo:rerun-if-changed=assets/studio/glyph-activity.svg");
    // dx 会给热补丁程序自动链接一套 Windows 图标，再嵌入同编号资源会导致
    // rust-lld 拒绝链接。普通开发窗口和发行版仍使用 GXboard 自己的图标。
    println!("cargo:rerun-if-env-changed=GXBOARD_DX_WRAPPER");
    if env::var_os("CARGO_FEATURE_HOT_RELOAD").is_some()
        && env::var_os("GXBOARD_DX_WRAPPER").is_some()
    {
        // 热补丁切换与 GPUI 重绘共用主线程，调试栈帧较大。只预留地址空间，
        // 让 Windows 按需提交栈页，普通构建不承担这部分开销。
        println!("cargo:rustc-link-arg=/STACK:16777216");
        return;
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    embed_icon("gxboard-studio", include_bytes!("assets/studio/glyph.svg"));
    embed_icon(
        "qingye-activity",
        include_bytes!("assets/studio/glyph-activity.svg"),
    );
}

fn embed_icon(binary: &str, source: &[u8]) {
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let tree = usvg::Tree::from_data(source, &usvg::Options::default()).unwrap();
    let sizes = [16_u32, 24, 32, 48, 64, 128, 256];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut pixels = Vec::new();
    for size in sizes {
        let mut img = tiny_skia::Pixmap::new(size, size).unwrap();
        let zoom = size as f32 / tree.size().width();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(zoom, zoom),
            &mut img.as_mut(),
        );
        let png = img.encode_png().unwrap();
        ico.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend(((6 + 16 * sizes.len() + pixels.len()) as u32).to_le_bytes());
        pixels.extend(png);
    }
    ico.extend(pixels);
    let icon = output.join(format!("{binary}.ico"));
    fs::write(&icon, ico).unwrap();
    let rc = output.join(format!("{binary}.rc"));
    fs::write(
        &rc,
        format!(
            "1 ICON \"{}\"\n",
            icon.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    embed_resource::compile_for(&rc, [binary], embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}
