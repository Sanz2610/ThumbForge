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
        _ => return Err(invalid("expected grayscale or RGB composite")),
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
    if compression > 1 {
        return Err(invalid("ZIP composites not supported"));
    }
    let stride = w * bytes;
    let scale = size.clamp(1, 1024) as usize;
    // For ordinary canvases, decode the merged pixels sequentially, then
    // filter down. Sampling one pixel per cell loses thin text and lines.
    let full = w * h <= 6_000_000 && w.max(h) > scale && scale >= 64;
    let dim = |n: usize| {
        if full || w.max(h) <= scale {
            n
        } else {
            (n * scale / w.max(h)).max(1)
        }
    };
    let (ow, oh) = (dim(w), dim(h));
    let mut img = image::RgbImage::new(ow as u32, oh as u32);
    let mut row = vec![0; stride];
    let mut pos = r.stream_position()?;
    let mut offsets = Vec::new();
    if compression == 1 {
        let width = if version == 1 { 2 } else { 4 };
        pos += (width * channels * h) as u64;
        offsets.push(pos);
        for _ in 0..colors * h {
            let n = if width == 2 { word(r)? as u64 } else { be(r)? };
            if n == 0 || n > (stride * 2 + 16) as u64 {
                return Err(invalid("invalid RLE row size"));
            }
            pos += n;
            offsets.push(pos);
        }
    }
    let mut budget = 128usize << 20;
    let mut cursor = r.stream_position()?;
    let mut packed = Vec::new();
    for c in 0..colors {
        for y in 0..oh {
            let index = c * h + (2 * y + 1) * h / (2 * oh);
            let (at, n) = if compression == 0 {
                (pos + (index * stride) as u64, stride)
            } else {
                (
                    offsets[index],
                    (offsets[index + 1] - offsets[index]) as usize,
                )
            };
            budget = budget
                .checked_sub(n + stride)
                .ok_or(invalid("composite exceeds work limit"))?;
            if cursor != at {
                r.seek(SeekFrom::Start(at))?;
            }
            cursor = at + n as u64;
            if compression == 0 {
                r.read_exact(&mut row)?;
            } else {
                packed.resize(n, 0);
                r.read_exact(&mut packed)?;
                unpack(&packed, &mut row)?;
            }
            for x in 0..ow {
                let value = row[((2 * x + 1) * w / (2 * ow)) * bytes];
                let pixel = &mut img[(x as u32, y as u32)];
                if colors == 1 {
                    pixel.0.fill(value);
                } else {
                    pixel[c] = value;
                }
            }
        }
    }
    Ok(Preview {
        image: if full {
            DynamicImage::ImageRgb8(img).resize(
                scale as u32,
                scale as u32,
                image::imageops::FilterType::Triangle,
            )
        } else {
            img.into()
        },
        source: "Photoshop composite",
    })
}
