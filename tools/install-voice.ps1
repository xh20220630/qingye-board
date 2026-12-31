param([string]$ModelCache)

$ErrorActionPreference = 'Stop'
$studio = Join-Path $PSScriptRoot '..\packages\voice-studio'
$venv = Join-Path $env:LOCALAPPDATA 'GXboard\voice-runtime\py312'
$python = Join-Path $venv 'Scripts\python.exe'
if (!(Test-Path -LiteralPath $python)) {
    uv venv --python 3.12 $venv
    if ($LASTEXITCODE) { throw 'Could not create the voice environment.' }
}
uv pip install --python $python -r (Join-Path $studio 'requirements.txt')
if ($LASTEXITCODE) { throw 'Could not install voice dependencies.' }
$arguments = @('-B', '-X', 'utf8', (Join-Path $studio 'install_models.py'))
if ($ModelCache) { $arguments += $ModelCache }
& $python @arguments
if ($LASTEXITCODE) { throw 'Speaker model installation failed.' }
