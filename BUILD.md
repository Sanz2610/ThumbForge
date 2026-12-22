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

For a repeatable folder test, use `.\cargo.cmd run --release --example bench_folder`.
Add `-- --shell` to include Windows thumbnail extraction using the installed
provider. The test creates 1,000 then 10,000 local files in a temporary folder.
It asks Windows to bypass the thumbnail cache and deletes the test files on exit.

To compare two versions on a local document, run
`.\tools\bench-psd.ps1 -File <path> -Before <old-exe> -After <new-exe>`.
It excludes one warm-up per version and alternates the order on each pass.
`.\tools\bench-large.ps1 -Before <old-exe> -After <new-exe>` creates a
temporary sparse PSB with a 5 GiB layer section and 600,000 PackBits rows.
This measures skipping layer bytes and scanning a long row table. It requires
a filesystem with sparse-file support.

### Signing

For a signed installer, pass `-SigningThumbprint` with the thumbprint of a
code-signing certificate in the current user's Personal certificate store.
The Windows SDK SignTool must be installed. The script applies a SHA-256
signature and RFC 3161 timestamp, checks the trust chain and signer, then
computes the download checksum. `-TimestampServer` overrides the default
DigiCert service. Without a thumbprint, the installer remains unsigned.

## Preview sources

- PSD/PSB: JPEG resource 1036 or 1033 and 8/16-bit merged grayscale, RGB
  and CMYK pixels. Raw and PackBits support row selection on large canvases.
  ZIP with or without prediction has a 64 MiB input and 96 MiB decoded limit.
  CMYK colors are approximate; no ICC conversion or print proofing.
- AI: XMP or the first PDF-compatible page via PDFium (32 MiB input limit).
- EPS: TIFF, including Illustrator's indexed TIFF with alpha, EPSI or XMP.
  For files without an embedded preview, a bounded parser draws basic
  paths, rectangles, fills and strokes (up to 2 MiB of vector input).
  Text, transforms, clipping and custom procedures are unsupported.
  ThumbForge does not run a PostScript interpreter.

The default Shell surrogate loads the provider. The installer registers
only the current user's thumbnail handlers. No background service is required.
Use trusted files. Native PDF rendering runs in the provider process.
