use std::io::Cursor;
use thumbforge::extract_at;

#[test]
fn plain_eps_bbox_origin_aspect_and_y_flip() {
    let eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%BoundingBox: 100 200 300 300\n\
newpath 1 0 0 setrgbcolor 100 200 200 50 rectfill\n\
newpath 0 0 1 setrgbcolor 100 250 200 50 rectfill\n\
showpage\n";
    let p = extract_at(&mut Cursor::new(eps), 64).unwrap();
    assert_eq!(p.source, "EPS vector");
    let img = p.image.to_rgb8();
    assert_eq!(img.dimensions(), (64, 32));
    assert_eq!(img[(32, 8)].0, [0, 0, 255]);
    assert_eq!(img[(32, 24)].0, [255, 0, 0]);
}

#[test]
fn hires_bbox_colors_and_aspect() {
    let eps = b"%!PS-Adobe-3.0 EPSF-3.0\n\
%%HiResBoundingBox: -10.5 0.25 89.5 50.25\n\
0.5 setgray -10.5 0.25 100 50 rectfill\n\
1 0 0 setrgbcolor 9.5 0.25 40 50 rectfill\n\
1 0 0 0 setcmykcolor 49.5 0.25 40 50 rectfill\n";
    let img = extract_at(&mut Cursor::new(eps), 100)
        .unwrap()
        .image
        .to_rgb8();
    assert_eq!(img.dimensions(), (100, 50));
    assert_eq!(img[(5, 25)].0, [128, 128, 128]);
    assert_eq!(img[(50, 25)].0, [255, 0, 0]);
    assert_eq!(img[(95, 25)].0, [0, 255, 255]);
    let small = extract_at(&mut Cursor::new(eps), 80)
        .unwrap()
        .image
        .to_rgb8();
    assert_eq!(small.dimensions(), (80, 40));
}

#[test]
fn subpaths_eofill_and_stroke_linewidth() {
    let eps = b"%!PS\n\
%%BoundingBox: 0 0 100 100\n\
newpath 1 0 0 setrgbcolor 0 0 100 100 re 25 25 50 50 re eofill\n\
newpath 0 0 1 setrgbcolor 6 setlinewidth 0 50 moveto 100 50 lineto stroke\n";
    let img = extract_at(&mut Cursor::new(eps), 100)
        .unwrap()
        .image
        .to_rgb8();
    assert_eq!(img.dimensions(), (100, 100));
    assert_eq!(img[(10, 10)].0, [255, 0, 0]);
    assert_eq!(img[(50, 25)].0, [255, 255, 255]);
    assert_eq!(img[(50, 50)].0, [0, 0, 255]);
    assert_eq!(img[(50, 48)].0, [0, 0, 255]);
    assert_eq!(img[(50, 40)].0, [255, 255, 255]);
    assert_eq!(img[(50, 10)].0, [255, 0, 0]);
}

#[test]
fn curves_closure_and_illustrator_aliases() {
    let eps = b"%!PS\n\
%%BoundingBox: 0 0 100 100\n\
1 0 0 rg 0 0 100 100 rectfill\n\
0 0 1 RG 8 w 0 50 m 100 50 L S\n\
1 0 1 0 k 0 80 30 20 rectfill\n\
0 1 0 setrgbcolor newpath 10 10 m 10 40 40 40 40 10 C h f\n";
    let img = extract_at(&mut Cursor::new(eps), 100)
        .unwrap()
        .image
        .to_rgb8();
    assert_eq!(img[(50, 50)].0, [0, 0, 255]);
    assert_eq!(img[(15, 10)].0, [0, 255, 0]);
    assert_eq!(img[(2, 9)].0, [0, 255, 0]);
    assert_eq!(img[(50, 95)].0, [255, 0, 0]);
    assert_eq!(img[(20, 75)].0, [0, 255, 0]);
}

#[test]
fn rectstroke_and_gsave_grestore() {
    let eps = b"%!PS\n\
%%BoundingBox: 0 0 100 100\n\
gsave 0 1 0 setrgbcolor 4 setlinewidth 10 10 80 80 rectstroke grestore\n\
1 0 0 setrgbcolor 40 40 20 20 rectfill\n";
    let img = extract_at(&mut Cursor::new(eps), 100)
        .unwrap()
        .image
        .to_rgb8();
    let border = img[(10, 50)].0;
    assert_eq!(border, [0, 255, 0]);
    assert_eq!(img[(50, 50)].0, [255, 0, 0]);
    assert_eq!(img[(50, 35)].0, [255, 255, 255]);
}

#[test]
fn vector_budget_rejects_repeated_overpainting() {
    let eps = format!(
        "%!PS\n%%BoundingBox: 0 0 256 256\n{}",
        "0 0 256 256 rectfill\n".repeat(513)
    );
    let err = extract_at(&mut Cursor::new(eps), 256).err().unwrap();
    assert!(err.to_string().contains("pixel budget"));
}

#[test]
fn skips_unsupported_or_malformed_eps() {
    let cases: &[&[u8]] = &[
        b"%!PS\nnewpath 0 0 moveto 10 10 lineto stroke\n",
        b"%!PS\n%%BoundingBox: 0 0 100\nnewpath 0 0 10 10 rectfill\n",
        b"%!PS\n%%BoundingBox: 10 10 0 0\nnewpath 0 0 10 10 rectfill\n",
        b"%!PS\n%%HiResBoundingBox: 0 0 nan 10\nnewpath 0 0 10 10 rectfill\n",
        b"%!PS\n%%BoundingBox: 0 0 10 10\n0 0 moveto\n",
        b"%!PS\n%%BoundingBox: 0 0 10 10\n1 0 0 setrgbcolor 0 0 10 10 rectfill\n1 0 0 setrgbcolor 0 0 moveto (x) show\n",
        b"%!PS\n%%BoundingBox: 0 0 10 10\n/foo { 0 0 10 10 rectfill } def\n",
        b"%!PS\n%%BoundingBox: 0 0 10 10\n1 0 0 setrgbcolor 0 0 10 10 rectfill\n2 0 0 setrgbcolor 0 0 moveto 10 10 lineto fill\n",
        b"%!PS\n%%BoundingBox: 0 0 10 10\n1 0 0 setrgbcolor 0 0 10 10 rectfill\n0 0 1e20 moveto\n",
        b"%!PS\n%%BoundingBox: 0 0 10 10\n1 0 0 setrgbcolor 0 0 10 10 rectfill\n0 0 0 0 100 100 translate\n",
        b"not postscript\n%%BoundingBox: 0 0 10 10\n",
    ];
    for case in cases {
        assert!(extract_at(&mut Cursor::new(case), 64).is_err());
    }
    let good = b"%!PS\n%%BoundingBox: 0 0 10 10\nnewpath 0 0 10 10 rectfill\n";
    let tiny = extract_at(&mut Cursor::new(good), 1)
        .unwrap()
        .image
        .to_rgb8();
    assert_eq!(tiny.dimensions(), (1, 1));
}
