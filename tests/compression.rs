use flate2::{Compression, write::ZlibEncoder};
use std::io::{Cursor, Write};
use thumbforge::extract_at;

fn header(psb: bool, width: u32, height: u32, depth: u16, mode: u16, compression: u16) -> Vec<u8> {
    let mut b = b"8BPS".to_vec();
    b.extend([0, if psb { 2 } else { 1 }]);
    b.resize(12, 0);
    b.extend(mode.to_be_bytes()); // grayscale=1, RGB=3, CMYK=4
    b.extend(height.to_be_bytes());
    b.extend(width.to_be_bytes());
    b.extend(depth.to_be_bytes());
    b.extend(mode.to_be_bytes());
    b.resize(if psb { 42 } else { 38 }, 0);
    b.extend(compression.to_be_bytes());
    b
}
fn compressed(data: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}
#[test]
fn inverted_cmyk_all_encodings() {
    for psb in [true, false] {
        for compression in 0..=3 {
            let mut b = header(psb, 2, 1, 8, 4, compression);
            let data = [0, 255, 255, 0, 255, 0, 255, 128];
            match compression {
                0 => b.extend(data),
                1 => {
                    for _ in 0..4 {
                        if psb {
                            b.extend([0; 2]);
                        }
                        b.extend([0, 3]);
                    }
                    for row in data.chunks_exact(2) {
                        b.push(1);
                        b.extend(row);
                    }
                }
                2 => b.extend(compressed(&data)),
                _ => b.extend(compressed(&[0, 255, 255, 1, 255, 1, 255, 129])),
            }
            let img = extract_at(&mut Cursor::new(b), 256)
                .unwrap()
                .image
                .to_rgb8();
            assert_eq!(img.as_raw(), &[0, 255, 255, 128, 0, 0]);
        }
    }
}

#[test]
fn predictor_uses_big_endian_words_and_resets_at_each_row() {
    let mut b = header(true, 3, 2, 16, 1, 3);
    b.extend(compressed(&[
        0x12, 255, 0, 1, 0xed, 0, 0xab, 0, 1, 0, 0xff, 0,
    ]));
    let img = extract_at(&mut Cursor::new(b), 16).unwrap().image.to_rgb8();
    let first: Vec<_> = img.pixels().map(|p| p[0]).collect();
    assert_eq!(first, [0x12, 0x13, 0, 0xab, 0xac, 0xab]);
}

#[test]
fn multistream_and_stream_validation() {
    let start = header(false, 1, 1, 8, 3, 2);
    let mut b = start.clone();
    for c in [1, 2, 3] {
        b.extend(compressed(&[c]));
    }
    let p = extract_at(&mut Cursor::new(b), 16).unwrap();
    assert_eq!(p.image.to_rgb8().as_raw(), &[1, 2, 3]);
    let valid = compressed(&[1, 2, 3]);
    for n in 0..valid.len() {
        let mut b = start.clone();
        b.extend(&valid[..n]);
        assert!(extract_at(&mut Cursor::new(b), 16).is_err());
    }
    let mut corrupt = valid;
    *corrupt.last_mut().unwrap() ^= 1;
    for bad in [compressed(&[0; 4]), compressed(&[1, 2]), corrupt] {
        let mut b = start.clone();
        b.extend(bad);
        assert!(extract_at(&mut Cursor::new(b), 16).is_err());
    }
    let huge = header(true, 300000, 300000, 16, 4, 3);
    assert!(extract_at(&mut Cursor::new(huge), 256).is_err());
}

#[test]
fn box_filter_preserves_thin_lines_and_plane_boundaries() {
    let mut b = header(false, 128, 4, 8, 3, 2);
    let mut pixels = [0; 128 * 4 * 3];
    for y in 0..4 {
        pixels[y * 128 + 1] = 255;
    }
    pixels[512..1024].fill(64);
    pixels[1024..].fill(23);
    b.extend(compressed(&pixels));
    let img = extract_at(&mut Cursor::new(b), 64).unwrap().image.to_rgb8();
    assert_eq!(img.dimensions(), (64, 2));
    assert_eq!(img[(0, 0)].0, [128, 64, 23]);
    assert_eq!(img[(1, 1)].0, [0, 64, 23]);
}

#[test]
fn selects_sparse_rle_rows_in_large_psb() {
    let mut b = header(true, 4096, 2048, 8, 1, 1);
    for _ in 0..2048 {
        b.extend(64u32.to_be_bytes());
    }
    for y in 0..2048 {
        for _ in 0..32 {
            b.extend([129, y as u8]);
        }
    }
    let img = extract_at(&mut Cursor::new(b), 256)
        .unwrap()
        .image
        .to_rgb8();
    assert_eq!(img.dimensions(), (256, 128));
    assert_eq!(img[(25, 0)].0, [8; 3]);
    assert_eq!(img[(230, 127)].0, [248; 3]);
}

#[test]
fn rle_lengths_cross_table_buffer_boundaries() {
    for psb in [false, true] {
        let height = 20001u32;
        let mut data = header(psb, 1, height, 8, 3, 1);
        for _ in 0..height * 3 {
            if psb {
                data.extend([0; 2]);
            }
            data.extend([0, 2]);
        }
        for c in [12, 43, 159] {
            for _ in 0..height {
                data.extend([0, c]);
            }
        }
        let p = extract_at(&mut Cursor::new(data), 256).unwrap();
        assert_eq!(p.image.width(), 1);
        assert!(p.image.to_rgb8().pixels().all(|p| p.0 == [12, 43, 159]));
    }
}

#[test]
fn zip_prediction_with_extra_channel_and_oversized_scanlines() {
    let mut data = header(true, 40960, 2, 8, 3, 3);
    data[13] = 4;
    let mut raw = Vec::new();
    for value in [11, 22, 33, 44] {
        for _ in 0..2 {
            raw.push(value);
            raw.resize(raw.len() + 40959, 0);
        }
    }
    data.extend(compressed(&raw));
    let p = extract_at(&mut Cursor::new(data), 512).unwrap();
    assert_eq!(p.image.width(), 512);
    assert!(p.image.to_rgb8().pixels().all(|p| p.0 == [11, 22, 33]));
}
