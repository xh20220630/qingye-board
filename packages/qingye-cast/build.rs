fn main() {
    println!("cargo:rerun-if-changed=src/d3d11.cpp");
    println!("cargo:rerun-if-changed=../qingye-upscale/include/qingye");
    cc::Build::new()
        .cpp(true)
        .include("../qingye-upscale/include")
        .flag_if_supported("/utf-8")
        .flag_if_supported("/std:c++17")
        .flag_if_supported("/EHsc")
        .file("src/d3d11.cpp")
        .compile("cast_video");
    for lib in [
        "d3d11",
        "d3dcompiler",
        "dxgi",
        "mfplat",
        "mfuuid",
        "mf",
        "wmcodecdspuuid",
        "ole32",
        "oleaut32",
        "strmiids",
        "user32",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }
}
