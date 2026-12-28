# Собирает загрузчик: один маленький exe, который ставит игру со значком на рабочем столе,
# обновляет её и себя и запускает.
#   pwsh tools/loader.ps1 -Out "F:\Загрузчик Денежной империи.exe" [-Address https://…/]
# Игру он ждёт по адресу ADDRESS из crates/loader/src/update.rs; -Address — другой адрес для этой сборки.
# Файлы, которые должны лежать по адресу, готовит tools/release.ps1.
# Меняете загрузчик — поднимите его версию в crates/loader/Cargo.toml и loader.rc,
# иначе уже розданные загрузчики новый не возьмут.
param(
    [Parameter(Mandatory)][string]$Out,
    [string]$Address
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
$target = Join-Path $root 'target/package'

$before = $env:RUSTFLAGS, $env:LOADER_ADDRESS
# библиотеки C++ внутри exe: на чужом компьютере их может не быть
$env:RUSTFLAGS = '-C target-feature=+crt-static'
$env:LOADER_ADDRESS = if ($Address) { $Address } else { $null }
try {
    cargo build --locked --release -p di_loader --manifest-path "$root/Cargo.toml" --target-dir $target
    if ($LASTEXITCODE) { throw 'Сборка не удалась' }
} finally {
    $env:RUSTFLAGS, $env:LOADER_ADDRESS = $before
}
Copy-Item "$target/release/loader.exe" $Out
"Готово: $Out"
