# Собрать выпуск: папку dist\Sabi <версия> с архивом .zip и консольную sabi-cli отдельно, в .tar.gz.
# Именно не в .zip: первые сборки 0.5.0 при обновлении берут из выпуска первый попавшийся .zip.
# У каждой версии своя папка: программа, открытая из прежней, сборке не мешает.
#
# Новый выпуск: поднять version в Cargo.toml, описать его в CHANGELOG.md (по-английски),
# закоммитить, поставить метку (git tag -a v<версия>) и запустить этот файл.
#
# Прежняя версия: dist.ps1 -Old 0.3.0 — соберётся из своей метки.
#
# Пробная сборка для друзей: dist.ps1 -Test (или -Dance -Test) — своя папка и архив с датой, выпуски не трогает.
#
# Sabi Dance: dist.ps1 -Dance. Версия у неё своя, в crates/mmd-app/Cargo.toml, метка — dance-v<версия>.
# Выпуск на GitHub надо создавать с --latest=false: Sabi 0.5.0 и старше ищет обновление в «последнем».
param([string]$Old, [switch]$Dance, [switch]$Test)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

# Лицензии библиотек, вошедших в программу: их условия требуют прикладывать тексты.
function Write-Licenses([string]$Package, [string]$Path, [string]$Name = 'Sabi') {
    $sources = Join-Path $(if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }) 'registry\src'
    $list = [Text.StringBuilder]::new("В $Name входят эти библиотеки. Сама программа — GNU GPL версии 3 или новее (LICENSE.txt).`n`n")
    $texts = [ordered]@{}
    $packages = cargo tree --locked -e normal --prefix none -f '{p}|{l}' -p $Package --target x86_64-pc-windows-msvc | Where-Object { $_ -notmatch '\(\*\)' } | Sort-Object -Unique
    if ($LASTEXITCODE -ne 0) { throw 'cargo tree failed' }
    foreach ($line in $packages) {
        if ($line -notmatch '^(\S+) v(\S+)( \(proc-macro\))?( \(\S.*[\\/]vendor[\\/].*\))?\|(.*)$') { continue }
        $name = "$($Matches[1])-$($Matches[2])"; $license = $Matches[5]; $own = $Matches[4]
        $folder = Get-Item $(if ($own) { $own.Trim(' ()'.ToCharArray()) } else { "$sources\*\$name" }) -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $folder) { throw "Не найден исходник библиотеки $name" }
        [void]$list.Append("$name — $license`n")
        Get-ChildItem $folder.FullName -Recurse -File | Where-Object { $_.Name -match '^(LICEN[SC]E|COPYING|NOTICE|OFL|UFL|COPYRIGHT)' -and $_.Extension -notin '.rs', '.html' } | ForEach-Object {
            $text = [IO.File]::ReadAllText($_.FullName).Replace("`r", '').Trim()
            if (-not $texts.Contains($text)) { $texts[$text] = [Collections.Generic.List[string]]::new() }
            if (-not $texts[$text].Contains($name)) { $texts[$text].Add($name) }
        }
    }
    foreach ($text in $texts.Keys) { [void]$list.Append("`n$('=' * 80)`n$($texts[$text] -join ', ')`n$('=' * 80)`n`n$text`n") }
    [IO.File]::WriteAllText($Path, $list.ToString().Replace("`n", "`r`n"))
}

# Исходники прежней версии лежат вне этой папки: иначе cargo взял бы здешние настройки сборки.
$source = $PSScriptRoot
$output = "$PSScriptRoot\target"
if ($Old) {
    $source = Join-Path $env:TEMP "sabi-$Old"
    $output = "$PSScriptRoot\target\old"
    git worktree add --quiet --detach $source "v$Old"
    if ($LASTEXITCODE -ne 0) { throw 'git worktree failed' }
}
try {
    Set-Location $source

    $product = if ($Dance) { 'Sabi Dance' } else { 'Sabi' }
    $exe = if ($Dance) { 'sabi-dance' } else { 'sabi' }
    $crate = if ($Dance) { 'mmd-app' } else { 'pmx-app' }
    $where = if ($Dance) { "$source\crates\mmd-app" } else { $source }

    $version = [regex]::Match([IO.File]::ReadAllText("$where\Cargo.toml"), '(?m)^version = "([^"]+)"').Groups[1].Value
    if (-not $version) { throw 'В Cargo.toml не найдена версия' }
    $log = if ($Dance) { "$where\CHANGELOG.md" } else { "$PSScriptRoot\CHANGELOG.md" }
    $news = [IO.File]::ReadAllText($log)
    if ($news -notmatch "(?m)^## $([regex]::Escape($version)) — ") { throw "В CHANGELOG.md нет версии $version" }

    $commit = git rev-parse --short HEAD
    if ($LASTEXITCODE -ne 0) { throw 'git rev-parse failed' }
    # Плюс: в сборку попали правки, которых в этом коммите нет.
    if (git status --porcelain) { $commit += '+' }
    $label = if ($Dance) { "dance-v$version" } else { "v$version" }
    $tag = git tag --points-at HEAD --list $label
    if ($commit.EndsWith('+') -or -not $tag) { Write-Warning "Это не выпуск: на коммите нет метки $label или есть незакоммиченные правки" }

    $env:PMX_BUILD = "$(Get-Date -Format 'yyyy-MM-dd'), $commit"
    try {
        cargo build --release --locked --target-dir $output
        if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    } finally {
        Remove-Item Env:PMX_BUILD
    }

    $title = if ($Test) { "$product $version (проба $(Get-Date -Format 'MM-dd HH-mm'))" } else { "$product $version" }
    $target = Join-Path $PSScriptRoot "dist\$title"
    if (Get-Process sabi, sabi-dance, pmx -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$target\*" }) { throw "Закройте программу, открытую из $target" }
    if (Test-Path $target) { Remove-Item $target -Recurse -Force }
    New-Item -ItemType Directory -Force $target | Out-Null

    # Без .pdb от этой самой сборки отчёт о падении не расшифровать, а следующая сборка его затрёт.
    New-Item -ItemType Directory -Force "$PSScriptRoot\target\symbols" | Out-Null
    Copy-Item "$output\release\$(if ($Dance) { 'sabi_dance' } else { 'sabi' }).pdb" "$PSScriptRoot\target\symbols\$title.pdb" -ErrorAction SilentlyContinue
    Copy-Item "$output\release\$exe.exe" $target
    Copy-Item 'LICENSE' "$target\LICENSE.txt"
    if ($Dance) {
        Copy-Item "$where\*.txt", $log $target
        New-Item -ItemType Directory "$target\lang" | Out-Null
        # Свои строки лежат поверх общих со словарём редактора; строка с тем же ключом ниже по файлу главнее.
        foreach ($language in 'en', 'ja', 'zh') {
            $text = [IO.File]::ReadAllText("$source\crates\pmx-app\lang\$language.txt").TrimEnd() + "`n" + [IO.File]::ReadAllText("$where\lang\$language.txt")
            [IO.File]::WriteAllText("$target\lang\$language.txt", $text)
        }
        Write-Licenses $crate "$target\Лицензии библиотек.txt" $product
        $archive = Join-Path $PSScriptRoot "dist\$title.zip"
        Compress-Archive -Path $target -DestinationPath $archive -Force
        Get-ChildItem $target -Recurse -File | Select-Object @{ n = 'File'; e = { $_.FullName.Substring($target.Length + 1) } }, Length
        "$archive ($([math]::Round((Get-Item $archive).Length / 1MB, 1)) МБ), сборка $version ($commit)"
        return
    }
    # В первых версиях есть ещё не всё.
    if (Test-Path 'plugins') { Copy-Item 'plugins' $target -Recurse }
    if (Test-Path 'docs') { Copy-Item 'docs\*.txt' $target }
    if (Test-Path 'CHANGELOG.md') { Copy-Item 'CHANGELOG.md' $target }
    if (Test-Path 'crates\pmx-app\lang') {
        New-Item -ItemType Directory "$target\lang" | Out-Null
        Copy-Item 'crates\pmx-app\lang\*.txt' "$target\lang"
    }

    Write-Licenses 'pmx-app' "$target\Лицензии библиотек.txt"

    if ($Test) {
        $archive = Join-Path $PSScriptRoot "dist\$title.zip"
        Compress-Archive -LiteralPath $target -DestinationPath $archive -Force
        "$archive, $commit"
        return
    }

    # До 0.4.0 включительно консольная утилита лежала рядом и звалась pmx.exe.
    $tool = if ([IO.File]::ReadAllText("$source\crates\pmx-cli\Cargo.toml") -match 'name = "sabi-cli"') { 'sabi-cli' } else { 'pmx' }
    if ($tool -eq 'pmx') {
        Get-ChildItem $target -Recurse -File -Include 'Как пользоваться.txt', 'ПРОЧТИ.md' | ForEach-Object {
            $text = [IO.File]::ReadAllText($_.FullName)
            $bom = [IO.File]::ReadAllBytes($_.FullName)[0] -eq 0xEF
            $text = $text.Replace('  pmx.exe  ', '  sabi-cli  (скачивается отдельно) ').Replace('pmx script ', 'sabi-cli script ')
            [IO.File]::WriteAllText($_.FullName, $text, [Text.UTF8Encoding]::new($bom))
        }
    }
    $cli = Join-Path $PSScriptRoot "dist\sabi-cli-$version"
    if (Test-Path $cli) { Remove-Item $cli -Recurse -Force }
    New-Item -ItemType Directory $cli | Out-Null
    Copy-Item "$output\release\$tool.exe" "$cli\sabi-cli.exe"
    Copy-Item 'LICENSE' "$cli\LICENSE.txt"
    Write-Licenses 'pmx-cli' "$cli\THIRD-PARTY-LICENSES.txt"
    & "$env:SystemRoot\System32\tar.exe" -czf "$cli.tar.gz" -C "$PSScriptRoot\dist" "sabi-cli-$version"
    if ($LASTEXITCODE -ne 0) { throw 'tar failed' }

    $archive = Join-Path $PSScriptRoot "dist\$title.zip"
    Compress-Archive -Path $target -DestinationPath $archive -Force

    Get-ChildItem $target -Recurse -File | Select-Object @{ n = 'File'; e = { $_.FullName.Substring($target.Length + 1) } }, Length
    "$archive ($([math]::Round((Get-Item $archive).Length / 1MB, 1)) МБ), сборка $version ($commit)"
} finally {
    Set-Location $PSScriptRoot
    if ($Old) { git worktree remove --force $source }
}
