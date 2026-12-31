[CmdletBinding()]
param(
    [switch]$Smoke,
    [switch]$Results,
    [switch]$SearchAI
)

$ErrorActionPreference = 'Stop'
$manifest = Join-Path $PSScriptRoot 'Cargo.toml'
if ($SearchAI) { $Results = $true }
if ($Results -and $Smoke) { throw 'Select a single verification mode.' }
if ($Results) {
    $example = 'douyin-view-check'
    $workspace = Join-Path $PSScriptRoot '../../Cargo.toml'
    $build = cargo build --manifest-path $workspace --locked --profile studio -p gxboard --features douyin-view-check --example $example --message-format=json-render-diagnostics
} else {
    $example = 'webview-check'
    $build = cargo build --manifest-path $manifest --locked -p douyin-brige --features webview-check --example $example --message-format=json-render-diagnostics
}
if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed.' }
$artifact = $build | ForEach-Object { ConvertFrom-Json -InputObject $_ } |
    Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq $example -and $_.executable } |
    Select-Object -Last 1
if (-not $artifact) { throw 'Missing WebView2 check executable.' }

# WebView2 在部分工作区的构建目录下创建控件会返回 E_ACCESSDENIED。
$folder = Join-Path $env:LOCALAPPDATA ('QingyeCheck-' + [Guid]::NewGuid().ToString('N'))
$directory = New-Item -Path $folder -ItemType Directory
$exe = Join-Path $directory.FullName "$example.exe"
$log = Join-Path $directory.FullName 'status.txt'
try {
    Copy-Item -LiteralPath $artifact.executable -Destination $exe
    $options = @{
        FilePath = $exe
        WorkingDirectory = $directory.FullName
        RedirectStandardOutput = $log
        Wait = $true
        PassThru = $true
        WindowStyle = 'Normal'
    }
    if ($SearchAI) { $options.ArgumentList = '--search-ai' }
    if ($Smoke) {
        $options.ArgumentList = '--smoke'
        $options.WindowStyle = 'Hidden'
    }
    $process = Start-Process @options
    Get-Content -LiteralPath $log -Encoding UTF8
    if ($process.ExitCode -ne 0) { throw 'WebView2 check failed.' }
} finally {
    foreach ($file in @($log, $exe)) {
        if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file -Force }
    }
    [System.IO.Directory]::Delete($directory.FullName, $false)
}
