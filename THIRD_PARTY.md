# Third-Party Notices

ThumbForge includes third-party software. The installer ships the complete
license and copyright texts under `licenses\` in the installation directory.
The same notices can be regenerated from this repository for public releases.

## Rust dependencies

ThumbForge's Rust dependencies are pinned in `Cargo.lock`. The script
`tools\notices.ps1` reads every registry package in `Cargo.lock` from the local
Cargo registry (system Cargo home or `.tools\cargo\registry\src`) and writes
`target\release\licenses\rust-notices.txt`.

The generated file contains each package name and version, the declared
license expression, the repository URL when published, package authors when
available, and the full published license and notice files. The workspace
package itself is skipped. The script fails if a locked package or license file
is missing; it does not silently omit dependencies.

Regenerate the Rust notices with:

```powershell
.\cargo.cmd fetch --locked
.\tools\notices.ps1
```

The result covers the direct dependencies listed in `Cargo.toml` (including
`base64`, `flate2`, `image`, `libloading`, `memchr`, `tiny-skia`, `windows` and `windows-core`) and all
transitive dependencies in `Cargo.lock`. The generated file is included in the
installer as `licenses\rust-notices.txt`.

## PDFium

ThumbForge loads `pdfium.dll` from the pypdfium2 5.16.0 wheel (PDFium
161.0.8216.0). `tools\get-pdfium.ps1` verifies the SHA-256 hashes of the wheel
and the DLL, copies `pdfium.dll` to `target\release`, and copies the pypdfium2
license files to `target\release\licenses`.

The bundled PDFium notices are kept in:

- `target\release\licenses\LICENSES` - Apache-2.0, BSD-3-Clause and CC-BY-4.0 texts.
- `target\release\licenses\BUILD_LICENSES` - PDFium, pdfium-binaries and the
  notices for libraries bundled in the PDFium build (including Abseil,
  FreeType, HarfBuzz, ICU, lcms, libjpeg-turbo, libpng, libtiff, libyuv,
  OpenJPEG, zlib and others).

The installer includes everything under `target\release\licenses` recursively
as `{app}\{version}\licenses`.

Upstream projects:

- PDFium: https://pdfium.googlesource.com/pdfium/
- pdfium-binaries: https://github.com/bblanchon/pdfium-binaries
- pypdfium2: https://github.com/pypdfium2-team/pypdfium2

## Release checklist

1. Run `.\cargo.cmd fetch --locked` to populate the local Cargo registry.
2. Run `.\tools\get-pdfium.ps1` to refresh `pdfium.dll` and its license files.
3. Run `.\tools\notices.ps1` to refresh `rust-notices.txt`.
4. Build the installer with `.\tools\build-installer.ps1`.
5. Confirm `licenses\rust-notices.txt`, `licenses\LICENSES` and
   `licenses\BUILD_LICENSES` are present and contain no local paths or private
   information.

The corresponding source code for the Rust packages is available from
crates.io, and the PDFium sources are available from the upstream projects
listed above.
