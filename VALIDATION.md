# ThumbForge 0.6.0 checks

The Manager test exports one valid file, reports one intentional failure,
then checks both files in a single cache process. Tests cover Unicode paths,
pause/resume, synthetic ZIP data, RGB, grayscale, inverted CMYK, bounds on
decoded data, checksums, short PackBits rows, and vector-only EPS artwork.
The vector tests also reject unsupported operators and excessive overpainting.

All 29 release tests passed on Windows 11 x64. After upgrading from 0.5.0,
the installed DLL passed refresh and cache-only reads for all four formats,
plus a ZIP CMYK PSD and a vector EPS with no embedded preview. These are
synthetic fixtures. The stock EPS folder used for 0.5.0 was unavailable
during the final 0.6.0 regression run.

## PSD and PSB

Each figure is the median of five alternating runs after one warm-up per
version. The CLI measures extraction before PNG encoding and reports its
process peak working set. The sparse test uses a 1024 × 200000 PackBits
PSB with a 5 GiB hole in place of layer data.

| Sample | Version | Extract | Peak KiB | Bytes read |
| --- | --- | ---: | ---: | ---: |
| Local 525 MB PSD | 0.5.0 | 143.14 ms | 26188 | 2932377 |
| Local 525 MB PSD | 0.6.0 | 96.89 ms | 7628 | 2932377 |
| Sparse PSB | 0.5.0 | 12.11 ms | 15312 | 15010880 |
| Sparse PSB | 0.6.0 | 6.34 ms | 6192 | 8724226 |

The PSD preview was 512 × 326 in both versions. Rounding instead of truncating
the PSB's short edge changed its width from 2 to 3 pixels at 512 pixels high.
These two examples do not establish typical performance for all documents.

## Folder benchmark

| Files | 0.6.0 engine | 0.6.0 Windows Shell | Shell median / p95 per file |
| ---: | ---: | ---: | ---: |
| 1,000 | 0.548 s | 9.06 s | 8.59 / 10.48 ms |
| 10,000 | 4.68 s | 85.36 s | 8.29 / 10.13 ms |

Folder tests use four generated 256 × 128 samples repeated equally across
distinct files. Input generation and deletion are excluded. The first 1,000
files are reused in the 10,000-file pass. Filesystem caching is uncontrolled.
The Shell test uses `IThumbnailCache` with `WTS_EXTRACTDONOTCACHE`, one file
at a time. Client memory excludes the Windows COM surrogate. These are not
Explorer window launch times or a measurement of a real 10,000-file archive.

## Previous release: 0.5.0

## EPS export

One local folder contained 12 Illustrator EPS files (97,084,408 bytes).
Nine used indexed TIFF with an alpha channel. Three had an XMP preview
in a plain PostScript document. The files are not part of this repository.

`tools/bench-eps.ps1` ran each version three times on the same Windows PC.
Each run launched one CLI process and exported all readable previews to PNG.

| Version | PNG files | Elapsed ms | Peak working set (KiB) |
| --- | ---: | --- | --- |
| 0.4.0 | 3/12 | 172, 79, 65 | 24612, 23172, 24004 |
| 0.5.0 | 12/12 | 197, 98, 77 | 21888, 21884, 21888 |

The two versions completed different amounts of work. The runs did not
control OS file caching and do not measure Explorer latency. The peak is
sampled by the CLI after each successful export.

After the in-place upgrade, Windows IThumbnailCache returned a new thumbnail
for each of the 12 EPS files at a requested size of 256 px. A subsequent
cache-only query returned all 12. All 15 Rust release tests passed, along
with the four-format Shell smoke test and the Manager self-test.

## Reproduction

See [BUILD.md](BUILD.md) for commands. Tests use synthetic data for PSD/PSB,
EPS palette and transparency, truncated buffers, invalid offsets, EPSI,
XMP, PDF rendering, COM initialization and bitmap dimensions.
The manager self-test includes one deliberately invalid file.
