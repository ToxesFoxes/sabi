# Выложить собранный выпуск на GitHub. Программа находит его там и предлагает обновиться.
#
# Сначала dist.ps1, затем git push с меткой, затем этот файл. Без -Publish он
# только показывает, что будет выложено: выпуск сразу увидят все.
# Если выпуск уже есть, его файлы и описание заменяются.
# Прежние версии: -Version 0.3.0; последней на странице остаётся версия из Cargo.toml.
param([string]$Version, [switch]$Publish)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

$cargo = [IO.File]::ReadAllText("$PSScriptRoot\Cargo.toml")
$newest = [regex]::Match($cargo, '(?m)^version = "([^"]+)"').Groups[1].Value
$repo = [regex]::Match($cargo, '(?m)^repository = "https://github.com/([^"]+)"').Groups[1].Value
if (-not $newest -or -not $repo) { throw 'В Cargo.toml нет версии или репозитория' }
if (-not $Version) { $Version = $newest }
if (-not (git tag --list "v$Version")) { throw "Нет метки v$Version" }

# Собрать выпуск должны были именно из коммита с этой меткой.
$folder = "$PSScriptRoot\dist\Sabi $Version"
$archive = "$folder.zip"
$tool = "$PSScriptRoot\dist\sabi-cli-$Version.tar.gz"
if (-not (Test-Path $tool)) { throw "Нет $tool. Запустите dist.ps1" }
if (-not (Test-Path "$folder\LICENSE.txt")) { throw "В $folder нет LICENSE.txt: GPL требует прикладывать её" }
$commit = git rev-parse --short "v$Version^{commit}"
$built = (Get-Item "$folder\sabi.exe").VersionInfo.ProductVersion
# В 0.1.0 номер в файл ещё не вписывался.
if (-not $built) { Write-Warning "В sabi.exe нет номера версии" }
elseif ($built -notlike "$Version (*, $commit)") { throw "Сборка не от метки v${Version}: «$built», а нужен $commit" }

# Описание выпуска — раздел этой версии из CHANGELOG.md.
$news = [IO.File]::ReadAllText("$PSScriptRoot\CHANGELOG.md").Replace("`r", '')
$notes = [regex]::Match($news, "(?ms)^## $([regex]::Escape($Version)) — [^\n]*\n(.*?)(?=^## |\z)").Groups[1].Value.Trim()
if (-not $notes) { throw "В CHANGELOG.md нет версии $Version" }
$notes += "`n`nThe command-line tool is a separate download: ``sabi-cli-$Version.tar.gz``."

"$repo, v$Version, $archive ($([math]::Round((Get-Item $archive).Length / 1MB, 1)) МБ)`n`n$notes`n"
if (-not $Publish) { 'Ничего не выложено. Выложить: добавьте -Publish'; return }

$file = New-TemporaryFile
try {
    [IO.File]::WriteAllText($file, $notes)
    $have = gh release list --repo $repo --limit 1000 --json tagName --jq '.[].tagName'
    if ($LASTEXITCODE -ne 0) { throw 'gh release list failed' }
    if ($have -contains "v$Version") {
        gh release upload "v$Version" $archive $tool --repo $repo --clobber
        if ($LASTEXITCODE -ne 0) { throw 'gh release upload failed' }
        gh release edit "v$Version" --repo $repo --notes-file $file
        if ($LASTEXITCODE -ne 0) { throw 'gh release edit failed' }
        return
    }
    $latest = "--latest=$(($Version -eq $newest).ToString().ToLower())"
    # Без --verify-tag gh сам поставил бы метку, если её забыли отправить.
    gh release create "v$Version" $archive $tool --repo $repo --title "Sabi $Version" --notes-file $file --verify-tag $latest
    if ($LASTEXITCODE -ne 0) { throw 'gh release create failed' }
} finally {
    Remove-Item $file
}
