@echo off
setlocal
set "THUMBFORGE_DEV=1"
if not exist "%~dp0.tools\cargo\bin\cargo.exe" (
    cargo.exe %*
    exit /b
)
set "CARGO_HOME=%~dp0.tools\cargo"
set "RUSTUP_HOME=%~dp0.tools\rustup"
set "PATH=%CARGO_HOME%\bin;%RUSTUP_HOME%\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained;%PATH%"
"%CARGO_HOME%\bin\cargo.exe" %*
