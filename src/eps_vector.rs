use image::RgbaImage;
use std::io;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

const MAX_INPUT: usize = 2 << 20;
const MAX_SIZE: u32 = 1024;
const MAX_NUMBER: f64 = 1e8;
const MAX_PIXEL_COORD: f64 = 16384.;
const MAX_TOKENS: usize = 150_000;
const MAX_OPERANDS: usize = 64;
const MAX_SAVED_STATES: usize = 64;
const MAX_PATH_COMMANDS: usize = 16_384;
const MAX_PATH_COMMANDS_PER_PATH: usize = 2048;
const MAX_DRAW_CALLS: usize = 2048;
const MAX_STROKE_PIXELS: f64 = 1024.;

fn bad(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

#[derive(Clone, Copy)]
struct BBox {
    llx: f64,
    lly: f64,
    urx: f64,
    ury: f64,
}

fn parse_number(token: &[u8]) -> Option<f64> {
    if token.is_empty() || !token.iter().any(u8::is_ascii_digit) {
        return None;
    }
    if !token
        .iter()
        .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e' | b'E'))
    {
        return None;
    }
    let value = std::str::from_utf8(token).ok()?.parse::<f64>().ok()?;
    if value.is_finite() && value.abs() <= MAX_NUMBER {
        Some(value)
    } else {
        None
    }
}

fn parse_integer(token: &[u8]) -> Option<f64> {
    if token.is_empty() {
        return None;
    }
    let digits = if matches!(token[0], b'+' | b'-') {
        &token[1..]
    } else {
        token
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let value = std::str::from_utf8(token).ok()?.parse::<f64>().ok()?;
    if value.is_finite() && value.abs() <= MAX_NUMBER {
        Some(value)
    } else {
        None
    }
}

fn bbox_values(rest: &[u8], integer: bool) -> io::Result<[f64; 4]> {
    let mut values = [0.0; 4];
    let mut i = 0;
    for value in &mut values {
        while i < rest.len() && rest[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < rest.len() && !rest[i].is_ascii_whitespace() {
            i += 1;
        }
        if start == i {
            return Err(bad("incomplete EPS bounding box"));
        }
        let parsed = if integer {
            parse_integer(&rest[start..i])
        } else {
            parse_number(&rest[start..i])
        };
        *value = parsed.ok_or(bad("invalid EPS bounding box number"))?;
    }
    while i < rest.len() && rest[i].is_ascii_whitespace() {
        i += 1;
    }
    if i != rest.len() {
        return Err(bad("trailing data in EPS bounding box"));
    }
    Ok(values)
}

fn bounding_box(data: &[u8]) -> io::Result<BBox> {
    let mut integer = None;
    let mut hires = None;
    for line in data.split(|&b| b == b'\n' || b == b'\r') {
        let mut start = 0;
        while start < line.len() && matches!(line[start], b' ' | b'\t') {
            start += 1;
        }
        let line = &line[start..];
        let (body, is_hires) = if let Some(body) = line.strip_prefix(b"%%HiResBoundingBox:") {
            (body, true)
        } else if let Some(body) = line.strip_prefix(b"%%BoundingBox:") {
            (body, false)
        } else {
            continue;
        };
        let trimmed = body
            .iter()
            .position(|b| !b.is_ascii_whitespace())
            .map(|i| &body[i..])
            .unwrap_or(&[]);
        if !is_hires && trimmed.starts_with(b"(atend)") {
            continue;
        }
        let v = bbox_values(body, !is_hires)?;
        let target = if is_hires { &mut hires } else { &mut integer };
        if target.is_none() {
            *target = Some(BBox {
                llx: v[0],
                lly: v[1],
                urx: v[2],
                ury: v[3],
            });
        }
    }
    let bbox = hires
        .or(integer)
        .ok_or(bad("EPS has no usable BoundingBox"))?;
    let width = bbox.urx - bbox.llx;
    let height = bbox.ury - bbox.lly;
    if !(width.is_finite()
        && height.is_finite()
        && width > 0.0
        && height > 0.0
        && width <= MAX_NUMBER
        && height <= MAX_NUMBER)
    {
        return Err(bad("invalid EPS bounding box extent"));
    }
    Ok(bbox)
}

#[derive(Clone, Copy)]
struct State {
    fill: [u8; 3],
    stroke: [u8; 3],
    line_width: f64,
    line_cap: LineCap,
    line_join: LineJoin,
    miter_limit: f32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            fill: [0; 3],
            stroke: [0; 3],
            line_width: 1.0,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Miter,
            miter_limit: 4.0,
        }
    }
}

struct Renderer<'a> {
    data: &'a [u8],
    pos: usize,
    tokens: usize,
    operands: Vec<f64>,
    llx: f64,
    ury: f64,
    sx: f64,
    sy: f64,
    stroke_scale: f64,
    pixmap: Pixmap,
    state: State,
    saved: Vec<State>,
    builder: PathBuilder,
    path_commands: usize,
    total_commands: usize,
    path_geometry: bool,
    current: Option<(f32, f32)>,
    subpath_start: Option<(f32, f32)>,
    draw_calls: usize,
    pixels_left: usize,
    painted: bool,
}

impl<'a> Renderer<'a> {
    fn new(data: &'a [u8], bbox: BBox, width: u32, height: u32) -> io::Result<Self> {
        let mut pixmap = Pixmap::new(width, height).ok_or(bad("could not allocate EPS canvas"))?;
        pixmap.fill(Color::from_rgba8(255, 255, 255, 255));
        let bw = bbox.urx - bbox.llx;
        let bh = bbox.ury - bbox.lly;
        let sx = width as f64 / bw;
        let sy = height as f64 / bh;
        let stroke_scale = (sx * sy).sqrt();
        if !(sx.is_finite()
            && sy.is_finite()
            && stroke_scale.is_finite()
            && sx > 0.0
            && sy > 0.0
            && stroke_scale > 0.0)
        {
            return Err(bad("invalid EPS coordinate scale"));
        }
        Ok(Self {
            data,
            pos: 0,
            tokens: 0,
            operands: Vec::new(),
            llx: bbox.llx,
            ury: bbox.ury,
            sx,
            sy,
            stroke_scale,
            pixmap,
            state: State::default(),
            saved: Vec::new(),
            builder: PathBuilder::new(),
            path_commands: 0,
            total_commands: 0,
            path_geometry: false,
            current: None,
            subpath_start: None,
            draw_calls: 0,
            pixels_left: 32 << 20,
            painted: false,
        })
    }

    fn next_token(&mut self) -> io::Result<Option<&'a [u8]>> {
        loop {
            while self.pos < self.data.len() && self.data[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            }
            if self.pos >= self.data.len() {
                return Ok(None);
            }
            let first = self.data[self.pos];
            if first == b'%' {
                while self.pos < self.data.len() && !matches!(self.data[self.pos], b'\n' | b'\r') {
                    self.pos += 1;
                }
                continue;
            }
            if matches!(
                first,
                b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'"'
            ) {
                return Err(bad("unsupported EPS token syntax"));
            }
            let start = self.pos;
            while self.pos < self.data.len() {
                let b = self.data[self.pos];
                if b.is_ascii_whitespace()
                    || matches!(
                        b,
                        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
                    )
                {
                    break;
                }
                self.pos += 1;
            }
            self.tokens += 1;
            if self.tokens > MAX_TOKENS {
                return Err(bad("EPS token limit exceeded"));
            }
            return Ok(Some(&self.data[start..self.pos]));
        }
    }

    fn args<const N: usize>(&mut self) -> io::Result<[f64; N]> {
        if self.operands.len() < N {
            return Err(bad("EPS operand stack underflow"));
        }
        let start = self.operands.len() - N;
        let mut out = [0.0; N];
        out.copy_from_slice(&self.operands[start..]);
        self.operands.truncate(start);
        Ok(out)
    }

    fn point(&self, x: f64, y: f64) -> io::Result<(f32, f32)> {
        let px = (x - self.llx) * self.sx;
        let py = (self.ury - y) * self.sy;
        if !(x.is_finite() && y.is_finite() && px.is_finite() && py.is_finite())
            || px.abs() > MAX_PIXEL_COORD
            || py.abs() > MAX_PIXEL_COORD
        {
            return Err(bad("EPS coordinate outside render bounds"));
        }
        let (fx, fy) = (px as f32, py as f32);
        if !(fx.is_finite() && fy.is_finite()) {
            return Err(bad("EPS coordinate outside render bounds"));
        }
        Ok((fx, fy))
    }

    fn note_command(&mut self, count: usize) -> io::Result<()> {
        self.path_commands = self
            .path_commands
            .checked_add(count)
            .ok_or(bad("EPS path complexity limit exceeded"))?;
        self.total_commands = self
            .total_commands
            .checked_add(count)
            .ok_or(bad("EPS path complexity limit exceeded"))?;
        if self.path_commands > MAX_PATH_COMMANDS_PER_PATH
            || self.total_commands > MAX_PATH_COMMANDS
        {
            return Err(bad("EPS path complexity limit exceeded"));
        }
        Ok(())
    }

    fn clear_path(&mut self) {
        self.builder = PathBuilder::new();
        self.path_commands = 0;
        self.path_geometry = false;
        self.current = None;
        self.subpath_start = None;
    }

    fn take_path(&mut self) -> io::Result<Option<tiny_skia::Path>> {
        let builder = std::mem::replace(&mut self.builder, PathBuilder::new());
        let geometry = self.path_geometry;
        self.path_commands = 0;
        self.path_geometry = false;
        self.current = None;
        self.subpath_start = None;
        if !geometry {
            return Ok(None);
        }
        builder
            .finish()
            .map(Some)
            .ok_or_else(|| bad("invalid EPS path"))
    }

    fn draw_call(&mut self, path: &tiny_skia::Path, stroke: f32) -> io::Result<()> {
        // A small EPS can overpaint its whole canvas thousands of times.
        let bounds = path.bounds();
        let w = (bounds.width() + stroke + 2.)
            .ceil()
            .min(self.pixmap.width() as f32) as usize;
        let h = (bounds.height() + stroke + 2.)
            .ceil()
            .min(self.pixmap.height() as f32) as usize;
        self.pixels_left = self
            .pixels_left
            .checked_sub(w * h)
            .ok_or(bad("EPS pixel budget exceeded"))?;
        self.draw_calls += 1;
        if self.draw_calls > MAX_DRAW_CALLS {
            return Err(bad("EPS drawing work limit exceeded"));
        }
        Ok(())
    }

    fn fill_path(
        &mut self,
        path: &tiny_skia::Path,
        rgb: [u8; 3],
        rule: FillRule,
    ) -> io::Result<()> {
        self.draw_call(path, 0.)?;
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255));
        paint.anti_alias = true;
        self.pixmap
            .fill_path(path, &paint, rule, Transform::identity(), None);
        self.painted = true;
        Ok(())
    }

    fn stroke_path(&mut self, path: &tiny_skia::Path, rgb: [u8; 3]) -> io::Result<()> {
        let width = self.state.line_width * self.stroke_scale;
        if !width.is_finite() || width <= 0.0 || width > MAX_STROKE_PIXELS {
            return Err(bad("EPS stroke width out of range"));
        }
        let width = width as f32;
        if !width.is_finite() || width <= 0.0 {
            return Err(bad("EPS stroke width out of range"));
        }
        self.draw_call(path, width)?;
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255));
        paint.anti_alias = true;
        let mut stroke = Stroke::default();
        stroke.width = width;
        stroke.line_cap = self.state.line_cap;
        stroke.line_join = self.state.line_join;
        stroke.miter_limit = self.state.miter_limit;
        self.pixmap
            .stroke_path(path, &paint, &stroke, Transform::identity(), None);
        self.painted = true;
        Ok(())
    }

    fn paint_current(&mut self, rule: FillRule, do_fill: bool, do_stroke: bool) -> io::Result<()> {
        let Some(path) = self.take_path()? else {
            return Ok(());
        };
        if do_fill {
            self.fill_path(&path, self.state.fill, rule)?;
        }
        if do_stroke {
            self.stroke_path(&path, self.state.stroke)?;
        }
        Ok(())
    }

    fn rect_path(&self, x: f64, y: f64, w: f64, h: f64) -> io::Result<Option<tiny_skia::Path>> {
        if w == 0.0 || h == 0.0 {
            return Ok(None);
        }
        let p0 = self.point(x, y)?;
        let p1 = self.point(x + w, y)?;
        let p2 = self.point(x + w, y + h)?;
        let p3 = self.point(x, y + h)?;
        let mut b = PathBuilder::new();
        b.move_to(p0.0, p0.1);
        b.line_to(p1.0, p1.1);
        b.line_to(p2.0, p2.1);
        b.line_to(p3.0, p3.1);
        b.close();
        b.finish()
            .map(Some)
            .ok_or_else(|| bad("invalid EPS rectangle"))
    }

    fn append_rect(&mut self, x: f64, y: f64, w: f64, h: f64) -> io::Result<()> {
        if w == 0.0 || h == 0.0 {
            return Ok(());
        }
        let p0 = self.point(x, y)?;
        let p1 = self.point(x + w, y)?;
        let p2 = self.point(x + w, y + h)?;
        let p3 = self.point(x, y + h)?;
        self.note_command(5)?;
        self.builder.move_to(p0.0, p0.1);
        self.builder.line_to(p1.0, p1.1);
        self.builder.line_to(p2.0, p2.1);
        self.builder.line_to(p3.0, p3.1);
        self.builder.close();
        self.current = Some(p0);
        self.subpath_start = Some(p0);
        self.path_geometry = true;
        Ok(())
    }

    fn close_subpath(&mut self) -> io::Result<()> {
        if self.current.is_none() {
            return Err(bad("EPS closepath without current point"));
        }
        self.note_command(1)?;
        self.builder.close();
        self.current = self.subpath_start;
        Ok(())
    }

    fn unit(v: f64) -> io::Result<f64> {
        if (0.0..=1.0).contains(&v) {
            Ok(v)
        } else {
            Err(bad("EPS color component out of range"))
        }
    }

    fn color_rgb(v: [f64; 3]) -> io::Result<[u8; 3]> {
        Ok([
            (Self::unit(v[0])? * 255.0).round() as u8,
            (Self::unit(v[1])? * 255.0).round() as u8,
            (Self::unit(v[2])? * 255.0).round() as u8,
        ])
    }

    fn color_gray(v: [f64; 1]) -> io::Result<[u8; 3]> {
        let g = (Self::unit(v[0])? * 255.0).round() as u8;
        Ok([g, g, g])
    }

    fn color_cmyk(v: [f64; 4]) -> io::Result<[u8; 3]> {
        let c = Self::unit(v[0])?;
        let m = Self::unit(v[1])?;
        let y = Self::unit(v[2])?;
        let k = Self::unit(v[3])?;
        let conv = |v: f64| ((1.0 - v) * (1.0 - k) * 255.0).round() as u8;
        Ok([conv(c), conv(m), conv(y)])
    }

    fn operator(&mut self, token: &[u8]) -> io::Result<()> {
        let op = std::str::from_utf8(token).map_err(|_| bad("unsupported EPS token"))?;
        match op {
            "moveto" | "m" => {
                let [x, y] = self.args::<2>()?;
                let p = self.point(x, y)?;
                self.note_command(1)?;
                self.builder.move_to(p.0, p.1);
                self.current = Some(p);
                self.subpath_start = Some(p);
            }
            "lineto" | "l" | "L" => {
                let [x, y] = self.args::<2>()?;
                if self.current.is_none() {
                    return Err(bad("EPS lineto without current point"));
                }
                let p = self.point(x, y)?;
                self.note_command(1)?;
                self.builder.line_to(p.0, p.1);
                self.current = Some(p);
                self.path_geometry = true;
            }
            "curveto" | "c" | "C" => {
                let [x1, y1, x2, y2, x3, y3] = self.args::<6>()?;
                if self.current.is_none() {
                    return Err(bad("EPS curveto without current point"));
                }
                let p1 = self.point(x1, y1)?;
                let p2 = self.point(x2, y2)?;
                let p3 = self.point(x3, y3)?;
                self.note_command(1)?;
                self.builder.cubic_to(p1.0, p1.1, p2.0, p2.1, p3.0, p3.1);
                self.current = Some(p3);
                self.path_geometry = true;
            }
            "v" => {
                let [x2, y2, x3, y3] = self.args::<4>()?;
                let Some(p0) = self.current else {
                    return Err(bad("EPS curveto without current point"));
                };
                let p2 = self.point(x2, y2)?;
                let p3 = self.point(x3, y3)?;
                self.note_command(1)?;
                self.builder.cubic_to(p0.0, p0.1, p2.0, p2.1, p3.0, p3.1);
                self.current = Some(p3);
                self.path_geometry = true;
            }
            "y" => {
                let [x1, y1, x3, y3] = self.args::<4>()?;
                if self.current.is_none() {
                    return Err(bad("EPS curveto without current point"));
                }
                let p1 = self.point(x1, y1)?;
                let p3 = self.point(x3, y3)?;
                self.note_command(1)?;
                self.builder.cubic_to(p1.0, p1.1, p3.0, p3.1, p3.0, p3.1);
                self.current = Some(p3);
                self.path_geometry = true;
            }
            "closepath" | "h" => self.close_subpath()?,
            "newpath" => self.clear_path(),
            "re" => {
                let [x, y, w, h] = self.args::<4>()?;
                self.append_rect(x, y, w, h)?;
            }
            "rectfill" => {
                let [x, y, w, h] = self.args::<4>()?;
                if let Some(path) = self.rect_path(x, y, w, h)? {
                    self.note_command(1)?;
                    self.fill_path(&path, self.state.fill, FillRule::Winding)?;
                }
            }
            "rectstroke" => {
                let [x, y, w, h] = self.args::<4>()?;
                if let Some(path) = self.rect_path(x, y, w, h)? {
                    self.note_command(1)?;
                    self.stroke_path(&path, self.state.stroke)?;
                }
            }
            "fill" | "f" => self.paint_current(FillRule::Winding, true, false)?,
            "eofill" | "f*" => self.paint_current(FillRule::EvenOdd, true, false)?,
            "stroke" | "S" => self.paint_current(FillRule::Winding, false, true)?,
            "s" => {
                if self.current.is_some() {
                    self.close_subpath()?;
                }
                self.paint_current(FillRule::Winding, false, true)?;
            }
            "b" => {
                if self.current.is_some() {
                    self.close_subpath()?;
                }
                self.paint_current(FillRule::Winding, true, true)?;
            }
            "B" => self.paint_current(FillRule::Winding, true, true)?,
            "b*" => {
                if self.current.is_some() {
                    self.close_subpath()?;
                }
                self.paint_current(FillRule::EvenOdd, true, true)?;
            }
            "B*" => self.paint_current(FillRule::EvenOdd, true, true)?,
            "n" => self.clear_path(),
            "setrgbcolor" => {
                let rgb = Self::color_rgb(self.args::<3>()?)?;
                self.state.fill = rgb;
                self.state.stroke = rgb;
            }
            "setgray" => {
                let rgb = Self::color_gray(self.args::<1>()?)?;
                self.state.fill = rgb;
                self.state.stroke = rgb;
            }
            "setcmykcolor" => {
                let rgb = Self::color_cmyk(self.args::<4>()?)?;
                self.state.fill = rgb;
                self.state.stroke = rgb;
            }
            "rg" => self.state.fill = Self::color_rgb(self.args::<3>()?)?,
            "RG" => self.state.stroke = Self::color_rgb(self.args::<3>()?)?,
            "g" => self.state.fill = Self::color_gray(self.args::<1>()?)?,
            "G" => self.state.stroke = Self::color_gray(self.args::<1>()?)?,
            "k" => self.state.fill = Self::color_cmyk(self.args::<4>()?)?,
            "K" => self.state.stroke = Self::color_cmyk(self.args::<4>()?)?,
            "setlinewidth" | "w" => {
                let [w] = self.args::<1>()?;
                if !(w.is_finite() && w > 0.0 && w <= MAX_NUMBER) {
                    return Err(bad("EPS line width out of range"));
                }
                self.state.line_width = w;
            }
            "setlinejoin" | "j" => {
                let [j] = self.args::<1>()?;
                self.state.line_join = match integer_code(j)? {
                    0 => LineJoin::Miter,
                    1 => LineJoin::Round,
                    2 => LineJoin::Bevel,
                    _ => return Err(bad("unsupported EPS line join")),
                };
            }
            "setlinecap" | "J" => {
                let [j] = self.args::<1>()?;
                self.state.line_cap = match integer_code(j)? {
                    0 => LineCap::Butt,
                    1 => LineCap::Round,
                    2 => LineCap::Square,
                    _ => return Err(bad("unsupported EPS line cap")),
                };
            }
            "setmiterlimit" | "M" => {
                let [m] = self.args::<1>()?;
                if !(m.is_finite() && (1.0..=1000.0).contains(&m)) {
                    return Err(bad("EPS miter limit out of range"));
                }
                self.state.miter_limit = m as f32;
            }
            "gsave" => {
                if self.saved.len() >= MAX_SAVED_STATES {
                    return Err(bad("EPS graphics state nesting limit exceeded"));
                }
                self.saved.push(self.state);
            }
            "grestore" => {
                self.state = self.saved.pop().ok_or(bad("EPS grestore underflow"))?;
            }
            "showpage" => {}
            _ => return Err(bad("unsupported EPS operator")),
        }
        Ok(())
    }

    fn run(mut self) -> io::Result<Self> {
        while let Some(token) = self.next_token()? {
            if let Some(value) = parse_number(token) {
                if self.operands.len() >= MAX_OPERANDS {
                    return Err(bad("EPS operand stack limit exceeded"));
                }
                self.operands.push(value);
            } else {
                self.operator(token)?;
            }
        }
        if !self.operands.is_empty() {
            return Err(bad("unconsumed EPS operands"));
        }
        if !self.painted {
            return Err(bad("EPS has no supported vector drawing"));
        }
        Ok(self)
    }
}

fn integer_code(value: f64) -> io::Result<i32> {
    if value.fract() != 0.0 || value.abs() > 1000.0 {
        return Err(bad("EPS integer parameter expected"));
    }
    Ok(value as i32)
}

pub fn render(data: &[u8], size: u32) -> io::Result<crate::Preview> {
    if data.len() > MAX_INPUT {
        return Err(bad("EPS exceeds 2 MiB vector render limit"));
    }
    if !data.starts_with(b"%!PS") {
        return Err(bad("not a plain PostScript EPS"));
    }
    if size == 0 || size > MAX_SIZE {
        return Err(bad("EPS render size out of range"));
    }
    let bbox = bounding_box(data)?;
    let width = bbox.urx - bbox.llx;
    let height = bbox.ury - bbox.lly;
    let (out_w, out_h) = if width >= height {
        let h = ((size as f64 * height / width).round() as u32).max(1);
        (size, h.min(size))
    } else {
        let w = ((size as f64 * width / height).round() as u32).max(1);
        (w.min(size), size)
    };
    if out_w == 0 || out_h == 0 || out_w > MAX_SIZE || out_h > MAX_SIZE {
        return Err(bad("EPS output dimensions out of range"));
    }
    let renderer = Renderer::new(data, bbox, out_w, out_h)?.run()?;
    let raw = renderer.pixmap.take();
    let image =
        RgbaImage::from_raw(out_w, out_h, raw).ok_or_else(|| bad("could not build EPS image"))?;
    Ok(crate::Preview {
        image: image.into(),
        source: "EPS vector",
    })
}
