# Собрать папку для пользователей: dist\Sabi
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
$target = Join-Path $PSScriptRoot 'dist\Sabi'
if (Test-Path $target) { Remove-Item $target -Recurse -Force }
New-Item -ItemType Directory -Force $target, "$target\lang" | Out-Null
Copy-Item 'target\release\sabi.exe', 'target\release\pmx.exe' $target
Copy-Item 'plugins' $target -Recurse
Copy-Item 'crates\pmx-app\lang\*.txt' "$target\lang"
Copy-Item 'docs\*.txt' $target
Get-ChildItem $target -Recurse -File | Select-Object @{ n = 'File'; e = { $_.FullName.Substring($target.Length + 1) } }, Length
