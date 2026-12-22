# Building on Windows x64

Install stable Rust, Windows PowerShell 5.1 and Inno Setup 6. Place `ISCC.exe`
on PATH if you installed it outside the default per-user directory. Run from
the repository root:

```powershell
.\tools\build-installer.ps1
.\Manager.ps1 -SelfTest
```

The build downloads the pinned PDFium package, verifies its SHA-256,
builds the Rust binaries, runs the release tests and writes
`dist\ThumbForge-Setup-x64.exe`. `cargo.cmd` uses the system toolchain
unless there is a local Rust installation under `.tools`.

After installation, `.\tools\shell-smoke.ps1` generates four local test
files and checks the Windows thumbnail cache. For a local EPS benchmark:

```powershell
.\tools\bench-eps.ps1 -Folder .\samples -Engine .\target\release\thumbforge.exe
```

The benchmark times one CLI process per pass including PNG export. It removes
its own temporary output. The manager and the Windows shell use different
processes, so their timings will differ.

## Preview sources

- PSD/PSB: JPEG resource 1036 or 1033. For a larger preview, ThumbForge
  tries raw or PackBits merged RGB/grayscale pixels at 8 or 16 bits.
- AI: XMP or the first PDF-compatible page via PDFium (32 MiB input limit).
- EPS: TIFF, including Illustrator's indexed TIFF with alpha, EPSI or XMP.
  ThumbForge does not execute PostScript.

The default Shell surrogate loads the provider. The installer registers
only the current user's thumbnail handlers. No background service is required.
Use trusted files. Native PDF rendering runs in the provider process.
