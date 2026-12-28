# Готовит все файлы выпуска одним запуском. Никуда их не отправляет.
#   pwsh tools/release.ps1 -Out "F:\Выпуск" [-Address https://…/]
# В папке -Out появятся шесть файлов: архив игры и latest.txt, загрузчик (exe и zip) и loader.txt,
# changes.txt. Выкладывать их вместе, имена не менять: по ним обновляются игра и загрузчик.
# Перед выпуском: версия игры — в Cargo.toml и crates/game/game.rc, список изменений —
# в docs/Что нового.txt. -Address — другой адрес обновлений, для проверки на своём компьютере.
param(
    [Parameter(Mandatory)][string]$Out,
    [string]$Address
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
if ((Test-Path $Out) -and (Get-ChildItem $Out -Force)) { throw "Папка не пустая: $Out" }

# Проверяем до долгой сборки. Пределы — как в `parse_changes` (crates/loader/src/update.rs).
$version = [regex]::Match((Get-Content "$root/Cargo.toml" -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
$first, $changes = Get-Content "$root/docs/Что нового.txt" | Where-Object { $_.Trim() }
if ($first.Trim() -ne $version) { throw "docs/Что нового.txt написан для версии $first, а игра — $version" }
if (-not $changes -or @($changes).Count -gt 7 -or ($changes | Where-Object Length -gt 110)) {
    throw 'В docs/Что нового.txt нужно от 1 до 7 строк не длиннее 110 знаков'
}

New-Item -ItemType Directory -Force $Out | Out-Null
$game = Join-Path $root 'target/release-game'
$loader = Join-Path $Out 'denezhnaya-imperiya-loader.exe'
& "$PSScriptRoot/package.ps1" -Out $game -Zip (Join-Path $Out 'denezhnaya-imperiya-windows.zip') -Address $Address
& "$PSScriptRoot/loader.ps1" -Out $loader -Address $Address

# В архиве у загрузчика русское имя: его видит игрок.
$named = Join-Path $root 'target/Загрузчик Денежной империи.exe'
Copy-Item $loader $named
Compress-Archive $named (Join-Path $Out 'denezhnaya-imperiya-loader.zip')
Remove-Item $named

$info = (Get-Item $loader).VersionInfo.FileVersionRaw.ToString(3)
if (-not (Select-String -Quiet -SimpleMatch "version = `"$info`"" "$root/crates/loader/Cargo.toml")) {
    throw "В loader.rc версия $info, а в crates/loader/Cargo.toml другая"
}
Set-Content (Join-Path $Out 'loader.txt') "$info $((Get-Item $loader).Length) $((Get-FileHash $loader).Hash.ToLower())"
Copy-Item "$root/docs/Что нового.txt" (Join-Path $Out 'changes.txt')

"Выпуск $version, загрузчик $info"
Get-ChildItem $Out | Select-Object Name, Length
