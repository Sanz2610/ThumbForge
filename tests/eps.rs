use std::io::Cursor;
use thumbforge::extract;

fn binary(tiff: &[u8], ps: &[u8]) -> Vec<u8> {
    let mut eps = vec![0xc5, 0xd0, 0xd3, 0xc6];
    eps.extend(30u32.to_le_bytes());
    eps.extend((ps.len() as u32).to_le_bytes());
    eps.extend([0; 8]);
    eps.extend((30 + ps.len() as u32).to_le_bytes());
    eps.extend((tiff.len() as u32).to_le_bytes());
    eps.extend([255, 255]);
    eps.extend(ps);
    eps.extend(tiff);
    eps
}

fn palette() -> Vec<u8> {
    let mut b = b"II\x2a\x00\x08\x00\x00\x00".to_vec();
    let tags: [(u16, u16, u32, u32); 10] = [
        (256, 3, 1, 2),
        (257, 3, 1, 1),
        (258, 3, 1, 8),
        (259, 3, 1, 1),
        (262, 3, 1, 3),
        (273, 4, 1, 134),
        (277, 3, 1, 2),
        (279, 4, 1, 4),
        (320, 3, 768, 138),
        (338, 3, 1, 1),
    ];
    b.extend((tags.len() as u16).to_le_bytes());
    for (key, kind, count, v) in tags {
        b.extend(key.to_le_bytes());
        b.extend(kind.to_le_bytes());
        b.extend(count.to_le_bytes());
        b.extend(v.to_le_bytes());
    }
    b.extend([0; 4]);
    b.extend([1, 255, 2, 0]);
    b.resize(138 + 1536, 0);
    b[141] = 253;
    b[141 + 512] = 75;
    b[141 + 1024] = 42;
    b
}

#[test]
fn illustrator_palette_and_alpha() {
    let p = extract(&mut Cursor::new(binary(&palette(), b"%!PS"))).unwrap();
    assert_eq!(p.source, "EPS indexed TIFF");
    assert_eq!(p.image.to_rgba8().as_raw(), &[253, 75, 42, 255, 0, 0, 0, 0]);
}

#[test]
fn invalid_palette_uses_postscript_preview() {
    let ps = b"%!PS\n%%BeginPreview: 2 1 1 1\n% 80\n%%EndPreview\n";
    for tiff in [&palette()[..120], &[], b"bad tiff"] {
        let p = extract(&mut Cursor::new(binary(tiff, ps))).unwrap();
        assert_eq!(p.source, "EPSI");
    }
}

#[test]
fn refuses_invalid_strip_and_palette_offsets() {
    for idx in [5, 8] {
        let mut b = palette();
        let at = 18 + idx * 12;
        b[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(extract(&mut Cursor::new(binary(&b, b"%!PS"))).is_err());
    }
}

#[test]
fn avoids_reading_the_entire_postscript_body() {
    let mut b = b"%!PS\n%%BeginPreview: 2 1 1 1\n% 80\n%%EndPreview\n".to_vec();
    b.resize(2 << 20, 0);
    let mut stream = Cursor::new(b);
    assert_eq!(extract(&mut stream).unwrap().source, "EPSI");
    assert_eq!(stream.position(), 512 << 10);
}
