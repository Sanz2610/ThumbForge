use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use std::io::{self, Cursor, Read, Seek, SeekFrom};
mod composite;
mod eps;
mod eps_vector;
mod pdf;
mod shell;
mod zip;

pub const DEFAULT_SIZE: u32 = 512;

const MAX: usize = 8 << 20;
fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

fn take<const N: usize>(r: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    r.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn be(r: &mut impl Read) -> io::Result<u64> {
    Ok(u32::from_be_bytes(take(r)?) as u64)
}

fn block(r: &mut impl Read, size: u64) -> io::Result<Vec<u8>> {
    if size > MAX as u64 {
        return Err(invalid("preview exceeds 8 MiB"));
    }
    let mut data = vec![0; size as usize];
    r.read_exact(&mut data)?;
    Ok(data)
}

fn decode(data: &[u8]) -> io::Result<DynamicImage> {
    let reader = ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    if !matches!(
        reader.format(),
        Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Tiff)
    ) {
        return Err(invalid("unknown preview encoding"));
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 << 20);
    let mut reader = reader;
    reader.limits(limits);
    reader.decode().map_err(io::Error::other)
}

pub struct Preview {
    pub image: DynamicImage,
    pub source: &'static str,
}

fn photoshop(r: &mut (impl Read + Seek), size: u32) -> io::Result<Preview> {
    let version = u16::from_be_bytes(take(r)?);
    if !matches!(version, 1 | 2) {
        return Err(invalid("unknown Photoshop version"));
    }
    r.seek(SeekFrom::Start(26))?;
    let color_size = be(r)?;
    r.seek_relative(color_size as i64)?;
    let len = be(r)?;
    let end = r.stream_position()? + len;
    // Image resource lengths remain 32-bit even in PSB.
    let requested = size;
    let mut embedded = None;
    let mut merged = true;
    for _ in 0..8192 {
        if r.stream_position()? + 12 > end {
            break;
        }
        if take::<4>(r)? != *b"8BIM" {
            if embedded.is_some() {
                break;
            }
            return Err(invalid("bad resource signature"));
        }
        let id = u16::from_be_bytes(take(r)?);
        let name = take::<1>(r)?[0] as i64;
        r.seek_relative(name | 1)?;
        let size = be(r)?;
        let next = r.stream_position()? + size + (size & 1);
        if next > end {
            if embedded.is_some() {
                break;
            }
            return Err(invalid("resource outside Photoshop section"));
        }
        // Version Info: a false hasRealMergedData flag means the composite
        // may be Photoshop's compatibility warning instead of the artwork.
        if id == 1057 && size >= 5 {
            let info = take::<5>(r)?;
            merged = info[4] != 0;
        }
        if matches!(id, 1033 | 1036) && size >= 28 {
            let header = take::<28>(r)?;
            let compressed = u32::from_be_bytes(header[20..24].try_into().unwrap()) as u64;
            if header[..4] == 1u32.to_be_bytes() && compressed <= size - 28 {
                let Ok(mut image) = block(r, compressed).and_then(|b| decode(&b)) else {
                    r.seek(SeekFrom::Start(next))?;
                    continue;
                };
                if id == 1033 {
                    let mut rgb = image.into_rgb8();
                    for p in rgb.pixels_mut() {
                        p.0.swap(0, 2);
                    }
                    image = rgb.into();
                }
                let enough = image.width().max(image.height()) >= requested;
                let preview = Preview {
                    image,
                    source: "Photoshop JPEG",
                };
                if enough {
                    return Ok(preview);
                }
                embedded = Some(preview);
            }
        }
        let remaining = next as i64 - r.stream_position()? as i64;
        r.seek_relative(remaining)?;
    }
    if !merged {
        return embedded.ok_or(invalid("no merged Photoshop preview"));
    }
    match (embedded, composite::read(r, version, end, requested)) {
        (Some(small), Ok(large))
            if large.image.width().max(large.image.height())
                > small.image.width().max(small.image.height()) =>
        {
            Ok(large)
        }
        (Some(small), _) => Ok(small),
        (None, result) => result,
    }
}

fn after<'a>(buf: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let i = memchr::memmem::find(buf, key)?;
    Some(&buf[i + key.len()..])
}

fn illustrator(data: &[u8]) -> io::Result<Preview> {
    for key in [b"<xmpGImg:image>".as_slice(), b"<xapGImg:image>"] {
        if let Some(body) = after(data, key) {
            let Some(end) = memchr::memchr(b'<', body) else {
                continue;
            };
            let encoded = &body[..end];
            let text = String::from_utf8_lossy(encoded)
                .replace("&#xA;", "")
                .replace("&#xD;", "");
            let clean: Vec<_> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
            if let Ok(bytes) = STANDARD.decode(clean) {
                return Ok(Preview {
                    image: decode(&bytes)?,
                    source: "XMP",
                });
            }
        }
    }
    if let Some(body) = after(data, b"%%BeginPreview:") {
        let mut lines = body.split(|b| matches!(b, b'\n' | b'\r'));
        let fields: Vec<_> = String::from_utf8_lossy(lines.next().unwrap())
            .split_whitespace()
            .take(4)
            .map(str::parse::<usize>)
            .collect::<Result<_, _>>()
            .map_err(|_| invalid("invalid EPSI header"))?;
        let [w, h, d, _] = fields[..] else {
            return Err(invalid("missing EPSI header"));
        };
        if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) || !matches!(d, 1 | 2 | 4 | 8) {
            return Err(invalid("unsupported EPSI dimensions or depth"));
        }
        let stride = (w * d).div_ceil(8);
        let hex = lines
            .filter(|line| !line.is_empty())
            .take_while(|l| l.starts_with(b"%") && !l.starts_with(b"%%"))
            .flat_map(|l| &l[1..])
            .filter(|c| !c.is_ascii_whitespace())
            .take(2 * stride * h)
            .map(|&c| (c as char).to_digit(16).ok_or(invalid("invalid EPSI hex")))
            .collect::<Result<Vec<_>, _>>()?;
        if hex.len() != 2 * stride * h {
            return Err(invalid("short EPSI preview"));
        }
        let pixels: Vec<_> = hex
            .chunks_exact(2)
            .map(|v| (v[0] * 16 + v[1]) as usize)
            .collect();
        let mask = (1usize << d) - 1;
        let gray = image::GrayImage::from_fn(w as u32, h as u32, |x, y| {
            let bit = x as usize * d;
            let value = (pixels[y as usize * stride + bit / 8] >> (8 - d - bit % 8)) & mask;
            image::Luma([(255 - value * 255 / mask) as u8])
        });
        return Ok(Preview {
            image: gray.into(),
            source: "EPSI",
        });
    }
    Err(invalid(
        "no supported embedded AI/EPS preview in first 8 MiB",
    ))
}

pub fn extract(r: &mut (impl Read + Seek)) -> io::Result<Preview> {
    extract_at(r, 512)
}

pub fn extract_at(r: &mut (impl Read + Seek), size: u32) -> io::Result<Preview> {
    r.rewind()?;
    match take::<4>(r)? {
        sig if sig == *b"8BPS" => photoshop(r, size),
        [0xc5, 0xd0, 0xd3, 0xc6] => eps::binary(r, size),
        [b'%', b'!', ..] | [b'%', b'P', b'D', b'F'] => {
            r.rewind()?;
            eps::scan(r, true, size)
        }
        _ => Err(invalid("unsupported file signature")),
    }
}
