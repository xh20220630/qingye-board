# 安装与内嵌 GPUI 匹配的 x64 Windows CLI，不修改 PATH 或替换系统中的其他 dx。
$ErrorActionPreference = 'Stop'
$version = '0.7.10'
$expected = '45eb4f87b7f86fdba8508ee7e0ef1f9e13cf8f2ffcc6a2d5858d0e8ea7dd1531'
$manifest = Join-Path $PSScriptRoot '../Cargo.toml'
$metadata = cargo metadata --manifest-path $manifest --no-deps --format-version 1 | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or !$metadata.target_directory) { throw 'Cargo 未返回构建目录。' }
$dir = Join-Path $metadata.target_directory "dev-tools/dx-$version"
New-Item -Path $dir -ItemType Directory -Force | Out-Null
$archive = Join-Path $dir 'dx.zip'
# 仅在官方发布包的校验值匹配后解压，下载失败时保留已安装的 CLI。
if (!(Test-Path -LiteralPath $archive) -or (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $expected) {
    Invoke-WebRequest -Uri "https://github.com/DioxusLabs/dioxus/releases/download/v$version/dx-x86_64-pc-windows-msvc.zip" -OutFile $archive
}
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $expected) {
    throw 'dx 压缩包校验失败，未安装。'
}
Expand-Archive -LiteralPath $archive -DestinationPath $dir -Force
& (Join-Path $dir 'dx.exe') --version
