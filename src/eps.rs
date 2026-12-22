use super::*;

// Illustrator writes classic TIFF with a single uncompressed strip of
// interleaved palette indices and alpha. Other layouts use the regular decoder.
fn indexed(b: &[u8]) -> Option<DynamicImage> {
    let le = match b.get(..4)? {
        b"II\x2a\0" => true,
        b"MM\0\x2a" => false,
        _ => return None,
    };
    let short = |p: usize| -> Option<u16> {
        let v = b.get(p..p + 2)?.try_into().ok()?;
        Some(if le {
            u16::from_le_bytes(v)
        } else {
            u16::from_be_bytes(v)
        })
    };
    let long = |p: usize| -> Option<usize> {
        let v = b.get(p..p + 4)?.try_into().ok()?;
        Some(
            (if le {
                u32::from_le_bytes(v)
            } else {
                u32::from_be_bytes(v)
            }) as usize,
        )
    };
    let ifd = long(4)?;
    let count = short(ifd)? as usize;
    if count > 256 {
        return None;
    }
    let mut tags = [None; 339];
    let mut map = None;
    for i in 0..count {
        let p = ifd + 2 + i * 12;
        let id = short(p)? as usize;
        let kind = short(p + 2)?;
        let n = long(p + 4)?;
        if id == 320 && kind == 3 && n == 768 {
            map = Some(long(p + 8)?);
        }
        if id < tags.len() && n == 1 {
            tags[id] = match kind {
                3 => Some(short(p + 8)? as usize),
                4 => Some(long(p + 8)?),
                _ => None,
            };
        }
    }
    let (w, h, channels) = (tags[256]?, tags[257]?, tags[277].unwrap_or(1));
    if !(1..=4096).contains(&w)
        || !(1..=4096).contains(&h)
        || tags[258]? != 8
        || tags[262]? != 3
        || tags[259].unwrap_or(1) != 1
        || tags[284].unwrap_or(1) != 1
        || tags[274].unwrap_or(1) != 1
        || !(1..=2).contains(&channels)
    {
        return None;
    }
    let alpha = tags[338].unwrap_or(0);
    if channels == 2 && !matches!(alpha, 1 | 2) {
        return None;
    }
    let start = tags[273]?;
    let len = w * h * channels;
    if tags[279]? != len {
        return None;
    }
    let pixels = b.get(start..start + len)?;
    let map = map?;
    let mut palette = [[0u8; 3]; 256];
    for (i, rgb) in palette.iter_mut().enumerate() {
        for (c, v) in rgb.iter_mut().enumerate() {
            *v = (short(map + 2 * (i + c * 256))? >> 8) as u8;
        }
    }
    let mut img = image::RgbaImage::new(w as u32, h as u32);
    for (dst, src) in img.pixels_mut().zip(pixels.chunks_exact(channels)) {
        let mut rgb = palette[src[0] as usize];
        let a = src.get(1).copied().unwrap_or(255);
        if alpha == 1 && (1..255).contains(&a) {
            for c in &mut rgb {
                *c = ((*c as u16 * 255 / a as u16).min(255)) as u8;
            }
        }
        dst.0 = [rgb[0], rgb[1], rgb[2], a];
    }
    Some(img.into())
}

pub(super) fn binary(r: &mut (impl Read + Seek), size: u32) -> io::Result<Preview> {
    let header = take::<26>(r)?;
    let field = |i: usize| u32::from_le_bytes(header[i..i + 4].try_into().unwrap()) as u64;
    let (offset, len) = (field(16), field(20));
    if offset >= 30 && (8..=MAX as u64).contains(&len) {
        r.seek(SeekFrom::Start(offset))?;
        if let Ok(b) = block(r, len) {
            if let Some(image) = indexed(&b) {
                return Ok(Preview {
                    image,
                    source: "EPS indexed TIFF",
                });
            }
            if let Ok(image) = decode(&b) {
                return Ok(Preview {
                    image,
                    source: "EPS TIFF",
                });
            }
        }
    }
    let (ps, n) = (field(0), field(4));
    if ps < 30 || n == 0 {
        return Err(invalid("no supported EPS preview"));
    }
    r.seek(SeekFrom::Start(ps))?;
    scan(&mut r.take(n), false, size)
}

pub(super) fn scan(r: &mut impl Read, pdf: bool, size: u32) -> io::Result<Preview> {
    const PREFIX: usize = 512 << 10;
    let mut data = Vec::with_capacity(PREFIX);
    r.take(PREFIX as u64).read_to_end(&mut data)?;
    if data.len() == PREFIX {
        if let Ok(p) = illustrator(&data) {
            return Ok(p);
        }
        r.take((MAX - PREFIX) as u64).read_to_end(&mut data)?;
    }
    match illustrator(&data) {
        Ok(preview) => Ok(preview),
        Err(_) if pdf && data.starts_with(b"%PDF-") => {
            const LIMIT: usize = 32 << 20;
            if data.len() == MAX {
                r.take((LIMIT + 1 - MAX) as u64).read_to_end(&mut data)?;
            }
            if data.len() > LIMIT {
                return Err(invalid("AI PDF exceeds 32 MiB render limit"));
            }
            pdf::render(data, size)
        }
        Err(_) if data.starts_with(b"%!PS") && data.len() < MAX => {
            crate::eps_vector::render(&data, size.clamp(1, 1024))
        }
        Err(e) => Err(e),
    }
}
