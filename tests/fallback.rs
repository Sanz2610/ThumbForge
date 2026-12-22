use std::io::Cursor;
use thumbforge::{extract, extract_at};

fn composite(psb: bool, rle: bool, gray: bool) -> Vec<u8> {
    let mut b = b"8BPS".to_vec();
    b.extend([0, if psb { 2 } else { 1 }]);
    b.resize(12, 0);
    b.extend([0, if gray { 1 } else { 3 }]);
    b.extend(2u32.to_be_bytes());
    b.extend(3u32.to_be_bytes());
    b.extend([0, if gray { 16 } else { 8 }, 0, if gray { 1 } else { 3 }]);
    b.extend([0; 8]);
    if psb {
        b.extend([0; 4]);
    }
    b.extend([0, 0, 0, 2, 8, 9]);
    b.extend([0, rle as u8]);
    if rle {
        for _ in 0..if gray { 2 } else { 6 } {
            if psb {
                b.extend([0; 2]);
            }
            b.extend([0, if gray { 7 } else { 2 }]);
        }
    }
    for n in 1..=if gray { 2 } else { 6 } {
        match (rle, gray) {
            (true, false) => b.extend([254, n]),
            (false, false) => b.extend([n; 3]),
            (_, true) => {
                if rle {
                    b.push(5);
                }
                b.extend([n, 0, n, 1, n, 2]);
            }
        }
    }
    b
}

#[test]
fn raw_and_packbits() {
    for psb in [false, true] {
        for rle in [false, true] {
            for gray in [false, true] {
                let b = composite(psb, rle, gray);
                let img = extract(&mut Cursor::new(&b)).unwrap().image.to_rgb8();
                assert_eq!(img.dimensions(), (3, 2));
                assert_eq!(img[(2, 1)].0, if gray { [2; 3] } else { [2, 4, 6] });
                let tiny = extract_at(&mut Cursor::new(&b), 1).unwrap().image.to_rgb8();
                assert_eq!(tiny.dimensions(), (1, 1));
                assert_eq!(tiny[(0, 0)], img[(1, 1)]);
                assert!(extract(&mut Cursor::new(&b[..b.len() - 1])).is_err());
            }
        }
    }
}
#[test]
fn rejects_packbits_overrun() {
    let mut data = composite(true, true, false);
    let i = data.len() - 2;
    data[i] = 253;
    assert!(extract(&mut Cursor::new(data)).is_err());
}

#[test]
fn pdf_artboard() {
    let paint = "1 0 0 rg 0 0 200 100 re f";
    let mut b = String::from("%PDF-1.4\n");
    let mut xref = String::from("xref\n0 5\n0000000000 65535 f \n");
    for (i, obj) in [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources << >> /Contents 4 0 R >>",
        &format!("<< /Length {} >>\nstream\n{paint}\nendstream", paint.len()),
    ]
    .iter()
    .enumerate()
    {
        xref.push_str(&format!("{:010} 00000 n \n", b.len()));
        b.push_str(&format!("{} 0 obj\n{obj}\nendobj\n", i + 1));
    }
    b.push_str(&format!(
        "{xref}trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        b.len()
    ));
    let img = extract_at(&mut Cursor::new(b), 128)
        .unwrap()
        .image
        .to_rgb8();
    assert_eq!(img.dimensions(), (128, 64));
    assert_eq!(img[(64, 32)].0, [255, 0, 0]);
}
