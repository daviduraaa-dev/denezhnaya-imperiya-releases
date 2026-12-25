@echo off
rem Builds and starts the latest version from GitHub (origin/main).
rem It lives in target\main, so unfinished work in this folder is never touched.
rem Saves stay in the "saves" folder next to this file.
setlocal
cd /d "%~dp0" || exit /b 1
set "SRC=target\main"
set "OUT=%SRC%\target\release"
set GIT_TERMINAL_PROMPT=0

echo Checking for updates...
git fetch --quiet origin main || echo No connection to GitHub. Using the version downloaded earlier.
if not exist "%SRC%\Cargo.toml" (
    git worktree prune
    git worktree add --force --detach "%SRC%" origin/main
) else (
    git -C "%SRC%" checkout --quiet --detach origin/main
)
if errorlevel 1 goto failed
git -C "%SRC%" log -1 --format="Version: %%h, %%cd" --date=format:"%%d.%%m.%%Y %%H:%%M"

cargo build --locked --release -p di_game --bins --manifest-path "%SRC%\Cargo.toml"
if errorlevel 1 goto failed
start "" "%OUT%\launcher.exe"
exit /b 0

:failed
echo.
echo THE UPDATE FAILED. If the game is open, close it and run play.cmd again.
echo Otherwise check Git, Rust, Visual Studio C++ Build Tools and Windows SDK.
if not exist "%OUT%\launcher.exe" (
    pause
    exit /b 1
)
echo Press any key to start the previous version.
pause >nul
start "" "%OUT%\launcher.exe"
