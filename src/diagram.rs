//! Small, dependency-free indexed PNG for MCP hosts. Render only resolved board
//! geometry, never the user's desktop or an external model or library file.
use crate::project::archive::crc32;
use serde_json::Value;
use std::collections::BTreeMap;

const W: usize = 800;
const H: usize = 576;
type Pt = [i32; 2];
const COLORS: &[u8] = &[
    19, 25, 36, 76, 106, 117, 246, 96, 84, 73, 151, 255, 255, 204, 90, 244, 249, 255, 105, 207,
    186, 139, 154, 184, 104, 46, 44, 32, 62, 110, 196, 134, 48, 255, 80, 220,
];

struct Canvas {
    buf: Vec<u8>,
    scale: f64,
    center: [f64; 2],
}
impl Canvas {
    /// Unrounded and unclipped, for shapes that reach outside a close-up.
    fn px(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        [
            (x - self.center[0]) * self.scale + W as f64 / 2.,
            (y - self.center[1]) * self.scale + H as f64 / 2.,
        ]
    }
    fn xy(&self, p: [f64; 2]) -> Pt {
        self.px(p).map(|v| v.round().clamp(-2000., 2000.) as i32)
    }
    /// Copper of its real width with round ends, never thinner than a pixel.
    fn stroke(&mut self, a: [f64; 2], b: [f64; 2], width: f64, color: u8) {
        let r = (width * 0.5).max(0.5);
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0] * d[0] + d[1] * d[1];
        let rows = clip(a[1].min(b[1]) - r, a[1].max(b[1]) + r, H);
        for row in rows {
            let y = row as f64 + 0.5;
            // The stretch of the line that can reach this row.
            let (mut lo, mut hi) = (0., 1.);
            if d[1].abs() > 1e-9 {
                let (s, t) = ((y - r - a[1]) / d[1], (y + r - a[1]) / d[1]);
                lo = s.min(t).clamp(0., 1.);
                hi = s.max(t).clamp(0., 1.);
            }
            let (s, t) = (a[0] + lo * d[0], a[0] + hi * d[0]);
            for col in clip(s.min(t) - r, s.max(t) + r, W) {
                let p = [col as f64 + 0.5 - a[0], y - a[1]];
                let t = if len > 0. {
                    ((p[0] * d[0] + p[1] * d[1]) / len).clamp(0., 1.)
                } else {
                    0.
                };
                if (p[0] - t * d[0]).hypot(p[1] - t * d[1]) <= r {
                    self.buf[row * W + col] = color;
                }
            }
        }
    }
    /// A pad in its real size, shape and rotation. Pad 1 has a white outline.
    fn pad(&mut self, at: [f64; 2], pad: &Value, first: bool) {
        let size = pair(&pad["size"])
            .unwrap_or([1., 1.])
            .map(|v| (v * self.scale).max(3.));
        let (sin, cos) = (-pad["angle"].as_f64().unwrap_or(0.))
            .to_radians()
            .sin_cos();
        let c = self.px(at);
        let turn = |x: f64, y: f64| [c[0] + x * cos - y * sin, c[1] + x * sin + y * cos];
        let (w, h) = (size[0] / 2., size[1] / 2.);
        if matches!(pad["shape"].as_str(), Some("circle" | "oval")) {
            let r = w.min(h);
            let (a, b) = (turn(r - w, r - h), turn(w - r, h - r));
            if first {
                self.stroke(a, b, 2. * r + 3., 5);
            }
            self.stroke(a, b, 2. * r, 4);
        } else {
            let box_ = [turn(-w, -h), turn(w, -h), turn(w, h), turn(-w, h)];
            self.fill(&box_, 4);
            if first {
                for i in 0..4 {
                    self.stroke(box_[i], box_[(i + 1) % 4], 1.5, 5);
                }
            }
        }
        if pad["through"] == true {
            let drill = pad["drill"].as_f64().filter(|d| *d > 0.);
            let d = drill.map_or(w.min(h) * 0.7, |d| d * self.scale);
            self.stroke(c, c, d, 0);
        }
    }
    fn dot(&mut self, [x, y]: Pt, r: i32, color: u8) {
        for j in -r..=r {
            for i in -r..=r {
                if i * i + j * j <= r * r
                    && (0..W as i32).contains(&(x + i))
                    && (0..H as i32).contains(&(y + j))
                {
                    self.buf[(y + j) as usize * W + (x + i) as usize] = color;
                }
            }
        }
    }
    fn line(&mut self, a: Pt, b: Pt, r: i32, color: u8) {
        let d = [b[0] - a[0], b[1] - a[1]];
        let n = d[0].abs().max(d[1].abs()).max(1);
        for t in 0..=n {
            if color != 7 || t % 10 < 5 {
                self.dot([a[0] + d[0] * t / n, a[1] + d[1] * t / n], r, color);
            }
        }
    }
    /// Even-odd scanline fill. KiCad fill polygons are fractured into one
    /// outline per region, so holes come out right without a hole list.
    fn fill(&mut self, poly: &[[f64; 2]], color: u8) {
        if poly.len() < 3 {
            return;
        }
        let ys = poly.iter().map(|p| p[1]);
        let top = ys.clone().fold(f64::MAX, f64::min).floor().max(0.) as usize;
        let bottom = ys.fold(f64::MIN, f64::max).ceil().min(H as f64 - 1.);
        if bottom < 0. {
            return;
        }
        let mut xs = vec![];
        for row in top..=bottom as usize {
            let y = row as f64 + 0.5;
            xs.clear();
            for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
                if (a[1] > y) != (b[1] > y) {
                    xs.push(a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
                }
            }
            xs.sort_by(f64::total_cmp);
            for [from, to] in xs.as_chunks::<2>().0 {
                let from = from.round().max(0.) as usize;
                let to = to.round().min(W as f64) as usize;
                for x in from..to {
                    self.buf[row * W + x] = color;
                }
            }
        }
    }
    fn label(&mut self, [x, y]: Pt, text: &str) {
        // Three columns by five rows. Each octal digit is one row.
        const FONT: [u16; 36] = [
            0o75557, 0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71111, 0o75757,
            0o75717, 0o25755, 0o65656, 0o74447, 0o65556, 0o74647, 0o74644, 0o74557, 0o55755,
            0o72227, 0o11152, 0o55655, 0o44447, 0o57755, 0o57775, 0o25552, 0o75744, 0o75573,
            0o65655, 0o34216, 0o72222, 0o55557, 0o55552, 0o55775, 0o55255, 0o55222, 0o71247,
        ];
        let left = x - 4 * text.len().min(10) as i32;
        for (k, ch) in text.chars().take(10).enumerate() {
            let bits = ch.to_digit(36).map_or(0o72702, |v| FONT[v as usize]);
            for i in 0..15 {
                if bits & (1 << (14 - i)) != 0 {
                    let p = [left + 8 * k as i32 + (i % 3) * 2, y + (i / 3) * 2];
                    for dx in 0..2 {
                        for dy in 0..2 {
                            self.dot([p[0] + dx, p[1] + dy], 0, 5);
                        }
                    }
                }
            }
        }
    }
}

fn clip(from: f64, to: f64, end: usize) -> std::ops::Range<usize> {
    let edge = |v: f64| v.clamp(0., end as f64) as usize;
    edge(from.floor())..edge(to.ceil())
}
fn pair(v: &Value) -> Option<[f64; 2]> {
    Some([v[0].as_f64()?, v[1].as_f64()?])
}
fn mm(v: &Value) -> Option<[f64; 2]> {
    Some(pair(v)?.map(|n| n / 1e6))
}
/// Draws the whole board, or the area in `frame.view`:
/// `region` [x0, y0, x1, y1] in mm, `layer` to show one copper layer and
/// `marks` [[x, y], ...] in mm, numbered from 1.
pub fn render(frame: &Value) -> Option<String> {
    let view = &frame["view"];
    let only = view["layer"].as_str();
    let shown = |layer: &Value| only.is_none_or(|l| layer == l);
    let scene = &frame["scene"];
    let parts = frame["pads"]["footprints"].as_array()?;
    let tracks = scene["tracks"].as_array()?;
    if parts.len() > 512 || tracks.len() > 5000 {
        return None;
    }
    let region: Vec<f64> = view["region"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64)
        .collect();
    let edges: Vec<_> = if let [x0, y0, x1, y1] = region[..] {
        vec![[x0, y0], [x1, y1]]
    } else {
        scene["art"]
            .as_array()?
            .iter()
            .filter(|g| g["layer"] == "Edge.Cuts")
            .flat_map(|g| {
                let points: Vec<_> = g["points"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(pair)
                    .collect();
                match points[..] {
                    // Centre and a point on the circle.
                    [c, e] if g["kind"] == "circle" => {
                        let r = (e[0] - c[0]).hypot(e[1] - c[1]);
                        vec![c.map(|v| v - r), c.map(|v| v + r)]
                    }
                    _ => points,
                }
            })
            .collect()
    };
    let mut lo = *edges.first()?;
    let mut hi = lo;
    for p in edges {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    if hi[0] <= lo[0] || hi[1] <= lo[1] {
        return None;
    }
    let mut c = Canvas {
        buf: vec![0; W * H],
        scale: ((W - 48) as f64 / (hi[0] - lo[0])).min((H - 48) as f64 / (hi[1] - lo[1])),
        center: [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5],
    };
    let mut nets = BTreeMap::new();
    let mut labels = vec![];
    for f in parts {
        let [x, y] = mm(&f["xy_nm"])?;
        let (sin, cos) = (-f["angle_deg"].as_f64()?).to_radians().sin_cos();
        let to_board = |[a, b]: [f64; 2]| [x + a * cos - b * sin, y + a * sin + b * cos];
        let mut top = c.xy([x, y])[1];
        let mut xs = vec![];
        let mut bottom = 0;
        for pad in f["pads"].as_array()? {
            let at = c.xy(mm(&pad["xy_nm"])?);
            xs.push(at[0]);
            top = top.min(at[1]);
            bottom = bottom.max(at[1]);
            if tracks.is_empty()
                && let Some(net) = pad["net"].as_str().filter(|s| !s.is_empty())
                && let Some(prev) = nets.insert(net, at)
            {
                c.line(prev, at, 0, 7);
            }
        }
        for g in scene["parts"][f["id"].as_str()?]["graphics"].as_array()? {
            if g["layer"] != "F.CrtYd" && g["layer"] != "B.CrtYd" {
                continue;
            }
            let points: Vec<_> = g["points"]
                .as_array()?
                .iter()
                .filter_map(pair)
                .map(to_board)
                .map(|p| c.xy(p))
                .collect();
            for p in &points {
                top = top.min(p[1]);
            }
            shape(&mut c, g, &points, 1);
        }
        if !xs.is_empty() {
            let mut at = [(*xs.iter().min()? + *xs.iter().max()?) / 2, top - 15];
            let (left, right) = (*xs.iter().min()?, *xs.iter().max()?);
            // Keep the name of a part that a close-up cuts through.
            if !region.is_empty()
                && right > 0
                && left < W as i32
                && bottom > 0
                && top < H as i32 - 30
            {
                at = [at[0].clamp(44, W as i32 - 44), at[1].max(24)];
            }
            labels.push(at);
        } else {
            labels.push(c.xy([x, y]));
        }
    }
    for g in scene["art"].as_array()? {
        if g["layer"] == "Edge.Cuts" {
            let pts: Vec<_> = g["points"]
                .as_array()?
                .iter()
                .filter_map(pair)
                .map(|p| c.xy(p))
                .collect();
            shape(&mut c, g, &pts, 6);
        }
    }
    // Actual KiCad fill when the board carries one, back side first. Islands
    // stand out in orange. Outlines are dashed so an unfilled zone still shows.
    let fills = scene["zones"].as_array().map_or(&[][..], Vec::as_slice);
    for side in ["B.Cu", "F.Cu"] {
        for g in fills
            .iter()
            .filter(|g| g["layer"] == side && shown(&g["layer"]))
        {
            let pts: Vec<_> = g["points"]
                .as_array()?
                .iter()
                .filter_map(pair)
                .map(|p| c.px(p))
                .collect();
            let color = if g["island"] == true {
                10
            } else if side == "F.Cu" {
                8
            } else {
                9
            };
            c.fill(&pts, color);
        }
    }
    let outlines = scene["zone_outlines"].as_array().into_iter().flatten();
    for g in outlines.filter(|g| shown(&g["layer"])) {
        let color = if g["layer"] == "B.Cu" { 3 } else { 2 };
        let pts: Vec<_> = g["points"]
            .as_array()?
            .iter()
            .filter_map(pair)
            .map(|p| c.xy(p))
            .collect();
        for (a, b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
            let d = [b[0] - a[0], b[1] - a[1]];
            let n = d[0].abs().max(d[1].abs()).max(1);
            for t in (0..=n).filter(|t| t % 8 < 4) {
                c.dot([a[0] + d[0] * t / n, a[1] + d[1] * t / n], 0, color);
            }
        }
    }
    for g in tracks.iter().filter(|g| shown(&g["layer"])) {
        let color = match g["layer"].as_str()? {
            "F.Cu" => 2,
            "B.Cu" => 3,
            _ => 1,
        };
        let width = g["width"].as_f64()? * c.scale;
        for pts in g["points"].as_array()?.windows(2) {
            c.stroke(c.px(pair(&pts[0])?), c.px(pair(&pts[1])?), width, color);
        }
    }
    for f in parts {
        // Same order in both lists: positions from one, shapes from the other.
        let shapes = &scene["parts"][f["id"].as_str()?]["pads"];
        for (i, pad) in f["pads"].as_array()?.iter().enumerate() {
            let other_side = only.is_some_and(|l| f["layer"] != l);
            if other_side && pad["through"] != true {
                continue;
            }
            let shape = if shapes[i].is_object() {
                &shapes[i]
            } else {
                pad
            };
            c.pad(mm(&pad["xy_nm"])?, shape, pad["number"] == "1");
        }
    }
    for v in scene["vias"].as_array()? {
        let p = c.px(pair(&v["xy"])?);
        let size = (v["size"].as_f64()? * c.scale).max(5.);
        let drill = size * v["drill"].as_f64()? / v["size"].as_f64()?;
        c.stroke(p, p, size, 5);
        c.stroke(p, p, drill, 0);
    }
    if parts.len() <= 80 {
        for (f, [x, y]) in parts.iter().zip(labels) {
            let text = f["ref"].as_str().unwrap_or("?");
            let w = 4 * text.len().min(10) as i32 + 2;
            let free = |cx: i32| {
                (y - 1..=y + 10).all(|row| {
                    (cx - w..=cx + w).all(|col| {
                        (0..W as i32).contains(&col)
                            && (0..H as i32).contains(&row)
                            && c.buf[row as usize * W + col as usize] == 0
                    })
                })
            };
            let cx = [x, x + w + 8, x - w - 8, x + w + 18, x - w - 18]
                .into_iter()
                .find(|&cx| free(cx))
                .unwrap_or(x);
            c.label([cx, y], text);
        }
    }
    let marks = view["marks"].as_array().into_iter().flatten();
    for (i, at) in marks.filter_map(pair).enumerate() {
        let at = c.px(at);
        for k in 0..48 {
            let corner = |k: i32| {
                let (sin, cos) = (k as f64 / 48. * std::f64::consts::TAU).sin_cos();
                [at[0] + 16. * cos, at[1] + 16. * sin]
            };
            c.stroke(corner(k), corner(k + 1), 2.5, 11);
        }
        // Rings can share a spot, so their numbers take turns around it.
        let dx = if i % 2 == 0 { 26 } else { -26 };
        let dy = if i % 4 < 2 { -20 } else { 12 };
        c.label([at[0] as i32 + dx, at[1] as i32 + dy], &(i + 1).to_string());
    }
    if !region.is_empty() {
        c.buf[(H - 24) * W..].fill(0);
    }
    // The longest round length that stays shorter than the first legend entry.
    let bar = [0.1, 0.2, 0.5, 1., 2., 5., 10., 20., 50., 100.]
        .into_iter()
        .rfind(|n| n * c.scale <= 90.);
    if let Some(n) = bar {
        let y = H as f64 - 6.;
        c.stroke([8., y], [8. + n * c.scale, y], 2., 5);
        let text = if n < 1. {
            format!("{}UM", (n * 1000.).round())
        } else {
            format!("{n}MM")
        };
        c.label([40, H as i32 - 21], &text);
    }
    for (i, (color, name)) in [
        (2, "FRONT"),
        (3, "BACK"),
        (4, "PAD"),
        (5, "VIA"),
        (8, "FILL"),
        (7, "NET"),
    ]
    .iter()
    .enumerate()
    {
        let x = 154 + 100 * i as i32;
        c.dot([x, 565], 4, *color);
        c.label([x + 32, 560], name);
    }
    Some(png(&c.buf))
}

fn shape(c: &mut Canvas, g: &Value, p: &[Pt], color: u8) {
    match p {
        [a, b] if g["kind"] == "rect" => {
            for corner in [[a[0], b[1]], [b[0], a[1]]] {
                c.line(*a, corner, 0, color);
                c.line(corner, *b, 0, color);
            }
        }
        [a, b] if g["kind"] == "circle" => {
            let r = ((b[0] - a[0]) as f64).hypot((b[1] - a[1]) as f64);
            for i in 0..360 {
                let (s, t) = (i as f64).to_radians().sin_cos();
                c.dot([a[0] + (r * t) as i32, a[1] + (r * s) as i32], 0, color);
            }
        }
        _ => {
            for pts in p.windows(2) {
                c.line(pts[0], pts[1], 0, color);
            }
        }
    }
}

// Four-bit palette, filter zero, uncompressed DEFLATE blocks.
fn png(pixels: &[u8]) -> String {
    fn chunk(out: &mut Vec<u8>, tag: &[u8; 4], bytes: &[u8]) {
        out.extend((bytes.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(tag);
        out.extend(bytes);
        out.extend(crc32(&out[start..]).to_be_bytes());
    }
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = (W as u32).to_be_bytes().to_vec();
    header.extend((H as u32).to_be_bytes());
    header.extend([4, 3, 0, 0, 0]);
    chunk(&mut bytes, b"IHDR", &header);
    chunk(&mut bytes, b"PLTE", COLORS);
    let mut raw = vec![];
    for row in pixels.as_chunks::<W>().0 {
        raw.push(0);
        raw.extend(row.as_chunks::<2>().0.iter().map(|p| p[0] << 4 | p[1]));
    }
    let mut z = vec![0x78, 1];
    let (mut a, mut b) = (1u32, 0u32);
    let blocks = raw.chunks(65535);
    let count = blocks.len();
    for (i, block) in blocks.enumerate() {
        let n = block.len() as u16;
        z.push(u8::from(i + 1 == count));
        z.extend(n.to_le_bytes());
        z.extend((!n).to_le_bytes());
        z.extend(block);
        for &v in block {
            a = (a + v as u32) % 65521;
            b = (b + a) % 65521;
        }
    }
    z.extend((b << 16 | a).to_be_bytes());
    chunk(&mut bytes, b"IDAT", &z);
    chunk(&mut bytes, b"IEND", &[]);
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for group in bytes.chunks(3) {
        let mut n = [0; 4];
        n[1..=group.len()].copy_from_slice(group);
        let bits = u32::from_be_bytes(n);
        for i in 0..4 {
            text.push(if i > group.len() {
                '='
            } else {
                ABC[((bits >> (18 - 6 * i)) & 63) as usize] as char
            });
        }
    }
    text
}
