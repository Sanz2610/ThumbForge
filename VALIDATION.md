# ThumbForge 0.5.0 checks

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

## Reproduction

See [BUILD.md](BUILD.md) for commands. Tests use synthetic data for PSD/PSB,
EPS palette and transparency, truncated buffers, invalid offsets, EPSI,
XMP, PDF rendering, COM initialization and bitmap dimensions.
The manager self-test includes one deliberately invalid file.
