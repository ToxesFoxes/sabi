# Выложить собранный выпуск на GitHub. Программа находит его там и предлагает обновиться.
#
# Сначала dist.ps1, затем git push с меткой, затем этот файл. Без -Publish он
# только показывает, что будет выложено: выпуск сразу увидят все.
param([switch]$Publish)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

$cargo = [IO.File]::ReadAllText("$PSScriptRoot\Cargo.toml")
$version = [regex]::Match($cargo, '(?m)^version = "([^"]+)"').Groups[1].Value
$repo = [regex]::Match($cargo, '(?m)^repository = "https://github.com/([^"]+)"').Groups[1].Value
if (-not $version -or -not $repo) { throw 'В Cargo.toml нет версии или репозитория' }
if (git status --porcelain) { throw 'Есть незакоммиченные правки' }
if (-not (git tag --points-at HEAD --list "v$version")) { throw "На коммите нет метки v$version" }

# Собрать выпуск должны были именно из этого коммита.
$archive = "$PSScriptRoot\dist\Sabi $version.zip"
$built = & "$PSScriptRoot\dist\Sabi $version\pmx.exe" --version
$commit = git rev-parse --short HEAD
if ($built -notlike "*$version*, $commit)") { throw "Сборка не от этого коммита: $built, а нужен $commit. Запустите dist.ps1" }

# Описание выпуска — раздел этой версии из «Что нового».
$news = [IO.File]::ReadAllText("$PSScriptRoot\docs\Что нового.txt").Replace("`r", '')
$section = [regex]::Match($news, "(?ms)^$([regex]::Escape($version)) — [^\n]*\n(.*?)(?=^\d+\.\d+\.\d+ — |\z)").Groups[1].Value
# Строки, перенесённые по ширине файла, на странице собираются обратно.
$notes = (($section.Trim() -split "\n" | ForEach-Object { $_.Trim() }) -join "`n").Trim()
if (-not $notes) { throw "В «Что нового.txt» нет версии $version" }

"$repo, v$version, $archive ($([math]::Round((Get-Item $archive).Length / 1MB, 1)) МБ)`n`n$notes`n"
if (-not $Publish) { 'Ничего не выложено. Выложить: .\release.ps1 -Publish'; return }

$file = New-TemporaryFile
try {
    [IO.File]::WriteAllText($file, $notes)
    # Без --verify-tag gh сам поставил бы метку, если её забыли отправить.
    gh release create "v$version" $archive --repo $repo --title "Sabi $version" --notes-file $file --verify-tag
    if ($LASTEXITCODE -ne 0) { throw 'gh release create failed' }
} finally {
    Remove-Item $file
}
