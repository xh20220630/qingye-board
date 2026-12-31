[CmdletBinding()]
param(
    [string] $Query = '',
    [string] $Folder = '',
    [switch] $Design,
    [switch] $ListFolders,
    [ValidateSet('auto','release','dev')][string] $Library = 'auto',
    [ValidateRange(1,40)][int] $Limit = 10,
    [ValidateRange(0,1000000)][int] $Offset = 0
)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

function Write-BookmarkResults([string] $Status, [int] $Total, [object[]] $Rows) {
    [ordered]@{
        status = $Status
        library = $Library
        total = $Total
        offset = $Offset
        items = @($Rows)
    } | ConvertTo-Json -Depth 5 -Compress
}

if (-not $env:LOCALAPPDATA) {
    Write-BookmarkResults 'unavailable' 0 @()
    return
}
$release = Join-Path $env:LOCALAPPDATA 'GXboard\bookmarks-v1.json'
$dev = Join-Path $env:LOCALAPPDATA 'GXboard-dev\bookmarks-v1.json'
if ($Library -eq 'auto') {
    $Library = if (Test-Path -LiteralPath $release -PathType Leaf) { 'release' } else { 'dev' }
}
$path = if ($Library -eq 'dev') { $dev } else { $release }
if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
    Write-BookmarkResults 'missing' 0 @()
    return
}
try {
    Add-Type -AssemblyName System.Security
    $wrapper = ConvertFrom-Json -InputObject ([IO.File]::ReadAllText($path, [Text.Encoding]::UTF8))
    $cipher = [Convert]::FromBase64String($wrapper.entries.dpapi)
    $bytes = [Security.Cryptography.ProtectedData]::Unprotect($cipher, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
    try {
        $entries = ConvertFrom-Json -InputObject ([Text.Encoding]::UTF8.GetString($bytes))
    } finally {
        [Array]::Clear($bytes, 0, $bytes.Length)
    }
} catch {
    Write-BookmarkResults 'unreadable' 0 @()
    return
}

$terms = @($Query.Trim().ToLowerInvariant() -split '\s+' | Where-Object { $_ -ne '' })
$designPattern = '(?i)(?<![a-z0-9])(?:ui|ux|uiux)(?![a-z0-9])|设计|交互|界面|灵感|组件库|排版|动效|配色|design|typography|inspiration|dribbble|behance|awwwards|mobbin|figma|godly\.website|lapa\.ninja|land-book|siteinspire'
$seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
$counts = @{}
$rows = [Collections.Generic.List[object]]::new()
$total = 0
foreach ($entry in $entries) {
    $label = [string]$entry.title
    $group = [string]$entry.folder
    if ($Folder -and $group.IndexOf($Folder, [StringComparison]::OrdinalIgnoreCase) -lt 0) { continue }
    $uri = $null
    if (-not [Uri]::TryCreate([string]$entry.url, [UriKind]::Absolute, [ref]$uri) -or
        $uri.Scheme -notin @('http','https') -or $uri.UserInfo -or -not $uri.Host) { continue }
    $link = $uri.GetLeftPart([UriPartial]::Path)
    $text = "$group $label $link".ToLowerInvariant()
    if ($Design -and $text -notmatch $designPattern) { continue }
    $include = $true
    foreach ($term in $terms) {
        if (-not $text.Contains($term)) { $include = $false; break }
    }
    if (-not $include) { continue }
    if ($ListFolders) {
        if (-not $group) { $group = '未分类' }
        $counts[$group]++
    } elseif ($seen.Add($link)) {
        if ($total -ge $Offset -and $rows.Count -lt $Limit) {
            $rows.Add([ordered]@{ title = $label; url = $link; folder = $group })
        }
        $total++
    }
}
if ($ListFolders) {
    $total = $counts.Count
    $groups = $counts.GetEnumerator() | Sort-Object -Property Value -Descending | Select-Object -Skip $Offset -First $Limit
    foreach ($group in $groups) {
        $rows.Add([ordered]@{ folder = $group.Key; count = $group.Value })
    }
}
Write-BookmarkResults 'ok' $total $rows.ToArray()
