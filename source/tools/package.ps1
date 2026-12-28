# Собирает готовую игру: папку с «Денежная империя.exe», которой не нужны Rust, Git и консоль.
#   pwsh tools/package.ps1 -Out "F:\Игра Денежная империя" [-Saves папка] [-Shortcut] [-Zip файл.zip] [-Address https://…/]
# -Saves    игра продолжает партии из этой папки; без ключа партии лежат рядом с игрой
# -Shortcut ярлык на рабочем столе
# -Zip      архив для другого компьютера: без партий и без saves.txt. Рядом появится latest.txt:
#           по нему загрузчик и лаунчер узнают о новой версии, выкладывать их вместе.
#           Все файлы выпуска сразу готовит tools/release.ps1
# -Address  откуда лаунчер берёт обновления; без ключа — ADDRESS из crates/loader/src/update.rs
# Повторный запуск обновляет игру. Партии в папке игры не меняются.
param(
    [Parameter(Mandatory)][string]$Out,
    [string]$Saves,
    [switch]$Shortcut,
    [string]$Zip,
    [string]$Address
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
$main = Join-Path $Out 'Денежная империя.exe'

$known = Test-Path (Join-Path $Out 'denezhnaya-imperiya.exe')
if (-not $known -and (Test-Path $Out) -and (Get-ChildItem $Out -Force)) {
    throw "В папке уже что-то лежит, и это не игра: $Out"
}

$target = Join-Path $root 'target/package'
$before = $env:RUSTFLAGS, $env:LOADER_ADDRESS
# библиотеки C++ внутри exe: на чужом компьютере их может не быть
$env:RUSTFLAGS = '-C target-feature=+crt-static'
$env:LOADER_ADDRESS = if ($Address) { $Address } else { $null }
try {
    cargo build --locked --release -p di_game --bins --manifest-path "$root/Cargo.toml" --target-dir $target
    if ($LASTEXITCODE) { throw 'Сборка не удалась' }
} finally {
    $env:RUSTFLAGS, $env:LOADER_ADDRESS = $before
}

New-Item -ItemType Directory -Force $Out | Out-Null
try {
    Copy-Item "$target/release/denezhnaya-imperiya.exe" $Out
    Copy-Item "$target/release/launcher.exe" $main
} catch {
    throw "Файлы игры заняты. Закройте игру и повторите. $_"
}
robocopy "$root/assets" "$Out/assets" /MIR /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw 'Не скопировалась папка assets' }
$global:LASTEXITCODE = 0
Copy-Item "$root/docs/Как играть.txt" $Out
if ($Saves) { Set-Content (Join-Path $Out 'saves.txt') (Resolve-Path $Saves).Path }

if ($Zip) {
    $Zip = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Zip)
    $files = 'Денежная империя.exe', 'denezhnaya-imperiya.exe', 'Как играть.txt', 'assets' | ForEach-Object { Join-Path $Out $_ }
    Compress-Archive $files $Zip -Force
    $version = (Get-Item (Join-Path $Out 'denezhnaya-imperiya.exe')).VersionInfo.FileVersionRaw.ToString(3)
    if (-not (Select-String -Quiet -SimpleMatch "version = `"$version`"" "$root/Cargo.toml")) {
        throw "В game.rc версия $version, а в Cargo.toml другая: загрузчик не заметит обновление"
    }
    $line = "$version $((Get-Item $Zip).Length) $((Get-FileHash $Zip).Hash.ToLower())"
    Set-Content (Join-Path (Split-Path $Zip) 'latest.txt') $line
}
if ($Shortcut) {
    $link = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Денежная империя.lnk'
    $lnk = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
    $lnk.TargetPath = $main
    $lnk.WorkingDirectory = $Out
    $lnk.IconLocation = "$main,0"
    $lnk.Save()
}
"Готово: $main"
