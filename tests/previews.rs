use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use std::io::Cursor;
use thumbforge::extract;

fn sample(fmt: ImageFormat) -> Vec<u8> {
    let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(12, 6, Rgb([255, 0, 0])));
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, fmt).unwrap();
    buf.into_inner()
}
fn ps(v: u16, id: u16) -> Vec<u8> {
    let jpeg = sample(ImageFormat::Jpeg);
    let mut r = b"8BIM\x04\x01\x02ab\0\0\0\0\x01x\0".to_vec();
    r.extend(b"8BIM");
    r.extend(id.to_be_bytes());
    r.extend([0, 0]);
    let n = jpeg.len() as u32;
    r.extend((28 + n).to_be_bytes());
    for val in [1, 12, 6, 36, 216, n, 0x00180001] {
        r.extend(val.to_be_bytes());
    }
    r.extend(jpeg);
    if n % 2 != 0 {
        r.push(0);
    }
    let mut file = b"8BPS".to_vec();
    file.extend(v.to_be_bytes());
    file.resize(30, 0);
    file.extend((r.len() as u32).to_be_bytes());
    file.extend(r);
    file
}
#[test]
fn use_merged_pixels_when_embedded_preview_is_too_small() {
    let mut b = ps(1, 1036);
    b[12..26].copy_from_slice(&[0, 3, 0, 0, 0, 100, 0, 0, 0, 200, 0, 8, 0, 3]);
    b.extend([0; 6]);
    b.extend(vec![0; 40000]);
    b.extend(vec![255; 20000]);
    let p = thumbforge::extract_at(&mut Cursor::new(&b), 128).unwrap();
    assert_eq!(p.source, "Photoshop composite");
    assert_eq!(p.image.to_rgb8()[(64, 32)].0, [0, 0, 255]);
    let small = thumbforge::extract_at(&mut Cursor::new(&b), 10).unwrap();
    assert_eq!(small.source, "Photoshop JPEG");
}
#[test]
fn psd_psb() {
    for (v, id) in [(1, 1036), (2, 1036), (1, 1033)] {
        let mut data = Cursor::new(ps(v, id));
        let img = extract(&mut data).unwrap().image.to_rgb8();
        assert_eq!(img.dimensions(), (12, 6));
        assert!(img[(0, 0)][if id == 1033 { 2 } else { 0 }] > 240);
    }
}
#[test]
fn truncated_psd() {
    let data = ps(1, 1036);
    for i in 0..data.len() - 1 {
        assert!(extract(&mut Cursor::new(&data[..i])).is_err());
    }
}
#[test]
fn ai_xmp() {
    let ai = format!(
        "%PDF-1.6\n<xmpGImg:image>&#xA;{}</xmpGImg:image>",
        STANDARD.encode(sample(ImageFormat::Jpeg))
    );
    assert_eq!(extract(&mut Cursor::new(ai)).unwrap().image.height(), 6);
}
#[test]
fn eps_tiff() {
    let mut data = vec![0xc5, 0xd0, 0xd3, 0xc6];
    let tiff = sample(ImageFormat::Tiff);
    data.resize(20, 0);
    data.extend(30u32.to_le_bytes());
    data.extend((tiff.len() as u32).to_le_bytes());
    data.extend([255, 255]);
    data.extend(tiff);
    assert_eq!(extract(&mut Cursor::new(data)).unwrap().image.width(), 12);
}
#[test]
fn eps_ascii() {
    let eps =
        b"%!PS-Adobe-3.0 EPSF-3.0\r\n%%BeginPreview: 3 2 1 2\r\n% a0\r\n% 40\r\n%%EndPreview\n";
    assert_eq!(
        extract(&mut Cursor::new(eps))
            .unwrap()
            .image
            .to_luma8()
            .as_raw(),
        &[0, 255, 0, 255, 0, 255]
    );
}
#[test]
fn rejects_invalid() {
    for b in [
        "%PDF-1.6",
        "%!PS\n%%BeginPreview: 9999999 1 1 1\n%00",
        "8BPS",
        "junk",
    ] {
        assert!(extract(&mut Cursor::new(b)).is_err());
    }
}
