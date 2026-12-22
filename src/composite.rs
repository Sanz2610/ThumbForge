use super::*;

fn word(r: &mut impl Read) -> io::Result<u16> {
    Ok(u16::from_be_bytes(take(r)?))
}

// PackBits runs cannot cross a scanline. Reject short or overlong rows.
fn unpack(mut data: &[u8], mut row: &mut [u8]) -> io::Result<()> {
    while !data.is_empty() {
        let code = take::<1>(&mut data)?[0];
        if code == 128 {
            continue;
        }
        let count = if code < 128 {
            code as usize + 1
        } else {
            257 - code as usize
        };
        let (dst, rest) = row
            .split_at_mut_checked(count)
            .ok_or(invalid("long PackBits run"))?;
        if code < 128 {
            data.read_exact(dst)?;
        } else {
            dst.fill(take::<1>(&mut data)?[0]);
        }
        row = rest;
    }
    if row.is_empty() {
        Ok(())
    } else {
        Err(invalid("short PackBits row"))
    }
}

pub(super) fn read(
    r: &mut (impl Read + Seek),
    version: u16,
    resources_end: u64,
    size: u32,
) -> io::Result<Preview> {
    r.seek(SeekFrom::Start(12))?;
    let channels = word(r)? as usize;
    let h = be(r)? as usize;
    let w = be(r)? as usize;
    let bytes = match word(r)? {
        8 => 1,
        16 => 2,
        _ => return Err(invalid("expected 8/16-bit Photoshop composite")),
    };
    let colors = match word(r)? {
        1 => 1,
        3 => 3,
        4 => 4,
        _ => return Err(invalid("expected grayscale, RGB or CMYK composite")),
    };
    let max = if version == 1 { 30000 } else { 300000 };
    if !(1..=max).contains(&w) || !(1..=max).contains(&h) || !(colors..=56).contains(&channels) {
        return Err(invalid("invalid Photoshop dimensions or channels"));
    }
    r.seek(SeekFrom::Start(resources_end))?;
    let layers = if version == 1 {
        be(r)?
    } else {
        u64::from_be_bytes(take(r)?)
    };
    let start = r
        .stream_position()?
        .checked_add(layers)
        .ok_or(invalid("invalid layer size"))?;
    r.seek(SeekFrom::Start(start))?;
    let compression = word(r)?;
    if compression > 3 {
        return Err(invalid("unknown Photoshop compression"));
    }
    let stride = w * bytes;
    let mut scale = size.clamp(1, 1024) as usize;
    if compression >= 2 && stride * h * channels > 96 << 20 {
        return Err(invalid("ZIP composite exceeds 96 MiB decode limit"));
    }
    // Reduce sampling density before starting a huge document. A partial
    // decode followed by rejection used to waste most of the I/O budget.
    if compression < 2 {
        let rows = (128usize << 20) / (colors * (3 * stride + 16));
        scale = scale.min((rows * w.max(h) / h).max(1));
    }
    // Use a streaming box filter on ordinary canvases: only a single
    // destination row of sums is live, regardless of input height.
    let average = w * h <= 6_000_000 && w.max(h) > scale && scale >= 64 && h <= 30000;
    let dim = |n: usize| {
        if w.max(h) <= scale {
            n
        } else {
            ((n * scale + w.max(h) / 2) / w.max(h)).max(1)
        }
    };
    let (ow, oh) = (dim(w), dim(h));
    let mut img = image::RgbImage::new(ow as u32, oh as u32);
    let mut row = vec![0; stride];
    let mut pos = r.stream_position()?;
    let samples = if average { h } else { oh };
    let selected = |y: usize| (2 * y + 1) * h / (2 * samples);
    let mut offsets = Vec::new();
    if compression == 1 {
        let width = if version == 1 { 2 } else { 4 };
        pos += (width * channels * h) as u64;
        // Store only the rows used in the thumbnail, not the full PSB table.
        offsets.reserve_exact(colors * samples);
        let mut table = vec![0u8; (width * h).min(32768)];
        for _ in 0..colors {
            let mut y = 0;
            let mut wanted = selected(0);
            let mut i = 0;
            while i < h {
                let count = ((h - i) * width).min(table.len());
                r.read_exact(&mut table[..count])?;
                for v in table[..count].chunks_exact(width) {
                    let n = if width == 2 {
                        u16::from_be_bytes([v[0], v[1]]) as usize
                    } else {
                        u32::from_be_bytes([v[0], v[1], v[2], v[3]]) as usize
                    };
                    if n == 0 || n > stride * 2 + 16 {
                        return Err(invalid("invalid RLE row size"));
                    }
                    if i == wanted {
                        offsets.push((pos, n));
                        y += 1;
                        wanted = if y < samples { selected(y) } else { h };
                    }
                    pos += n as u64;
                    i += 1;
                }
            }
        }
    }
    let mut cursor = r.stream_position()?;
    let mut packed = Vec::new();
    let columns: Vec<_> = (0..ow)
        .map(|x| {
            if average {
                (x * w / ow, (x + 1) * w / ow)
            } else {
                let i = (2 * x + 1) * w / (2 * ow);
                (i, i + 1)
            }
        })
        .collect();
    let mut sums = vec![0u32; ow];
    let mut first = 0;
    let mut dest = 0;
    let mut store = |c: usize, y: usize, row: &[u8]| {
        if y == 0 {
            dest = 0;
            first = 0;
        }
        if average {
            for (sum, &(left, right)) in sums.iter_mut().zip(&columns) {
                let input = &row[left * bytes..right * bytes];
                *sum += if bytes == 1 {
                    input.iter().map(|&v| v as u32).sum::<u32>()
                } else {
                    input.chunks_exact(2).map(|v| v[0] as u32).sum::<u32>()
                };
            }
            if y + 1 < (dest + 1) * h / oh {
                return;
            }
        }
        let line = &mut img.as_mut()[dest * ow * 3..(dest + 1) * ow * 3];
        for ((pixel, &(left, right)), sum) in line.chunks_exact_mut(3).zip(&columns).zip(&mut sums)
        {
            let value = if average {
                let count = ((right - left) * (y + 1 - first)) as u32;
                ((std::mem::take(sum) + count / 2) / count) as u8
            } else {
                row[left * bytes]
            };
            if colors == 1 {
                pixel.fill(value);
            } else if c < 3 {
                pixel[c] = value;
            } else {
                // PSD stores inverted CMYK. Use the black plane as a
                // multiplier for the inverted C/M/Y samples (no ICC proofing).
                for v in pixel {
                    *v = ((*v as u16 * value as u16 + 127) / 255) as u8;
                }
            }
        }
        first = y + 1;
        dest += 1;
    };
    if compression >= 2 {
        let mut decoder = zip::Rows::new(r);
        for c in 0..channels {
            let mut y = 0;
            for i in 0..h {
                decoder.read_row(&mut row, i == 0 && c > 0)?;
                if c < colors && y < samples && selected(y) == i {
                    if compression == 3 {
                        zip::undo_prediction(&mut row, bytes);
                    }
                    store(c, y, &row);
                    y += 1;
                }
            }
        }
        decoder.finish()?;
    } else {
        for c in 0..colors {
            for y in 0..samples {
                let (at, n) = if compression == 0 {
                    (pos + ((c * h + selected(y)) * stride) as u64, stride)
                } else {
                    offsets[c * samples + y]
                };
                if cursor != at {
                    r.seek_relative((at - cursor) as i64)?;
                }
                cursor = at + n as u64;
                if compression == 0 {
                    r.read_exact(&mut row)?;
                } else {
                    packed.resize(n, 0);
                    r.read_exact(&mut packed)?;
                    unpack(&packed, &mut row)?;
                }
                store(c, y, &row);
            }
        }
    }
    Ok(Preview {
        image: img.into(),
        source: "Photoshop composite",
    })
}
