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
    186, 139, 154, 184, 104, 46, 44, 32, 62, 110, 196, 134, 48,
];

struct Canvas {
    buf: Vec<u8>,
    scale: f64,
    center: [f64; 2],
}
impl Canvas {
    fn xy(&self, [x, y]: [f64; 2]) -> Pt {
        let pixel = |v: f64| v.round().clamp(-2000., 2000.) as i32;
        [
            pixel((x - self.center[0]) * self.scale + W as f64 / 2.),
            pixel((y - self.center[1]) * self.scale + H as f64 / 2.),
        ]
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

fn pair(v: &Value) -> Option<[f64; 2]> {
    Some([v[0].as_f64()?, v[1].as_f64()?])
}
fn mm(v: &Value) -> Option<[f64; 2]> {
    Some(pair(v)?.map(|n| n / 1e6))
}
pub fn render(frame: &Value) -> Option<String> {
    let scene = &frame["scene"];
    let parts = frame["pads"]["footprints"].as_array()?;
    let tracks = scene["tracks"].as_array()?;
    if parts.len() > 512 || tracks.len() > 5000 {
        return None;
    }
    let edges: Vec<_> = scene["art"]
        .as_array()?
        .iter()
        .filter(|g| g["layer"] == "Edge.Cuts")
        .flat_map(|g| g["points"].as_array().into_iter().flatten())
        .filter_map(pair)
        .collect();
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
        for pad in f["pads"].as_array()? {
            let at = c.xy(mm(&pad["xy_nm"])?);
            xs.push(at[0]);
            top = top.min(at[1]);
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
            labels.push([(*xs.iter().min()? + *xs.iter().max()?) / 2, top - 15]);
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
        for g in fills.iter().filter(|g| g["layer"] == side) {
            let pts: Vec<_> = g["points"]
                .as_array()?
                .iter()
                .filter_map(pair)
                .map(|p| {
                    let [x, y] = c.xy(p);
                    [x as f64, y as f64]
                })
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
    for g in scene["zone_outlines"].as_array().into_iter().flatten() {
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
    for g in tracks {
        let color = match g["layer"].as_str()? {
            "F.Cu" => 2,
            "B.Cu" => 3,
            _ => 1,
        };
        let r = (g["width"].as_f64()? * c.scale * 0.5).round().clamp(1., 6.) as i32;
        for pts in g["points"].as_array()?.windows(2) {
            c.line(c.xy(pair(&pts[0])?), c.xy(pair(&pts[1])?), r, color);
        }
    }
    for f in parts {
        for pad in f["pads"].as_array()? {
            let p = c.xy(mm(&pad["xy_nm"])?);
            let size = pair(&pad["size"]).unwrap_or([1., 1.]);
            let r = (size[0].min(size[1]) * c.scale * 0.5)
                .round()
                .clamp(2., 12.) as i32;
            if pad["number"] == "1" {
                for y in -r..=r {
                    c.line([p[0] - r, p[1] + y], [p[0] + r, p[1] + y], 0, 4);
                }
            } else {
                c.dot(p, r, 4);
            }
            if pad["through"] == true {
                c.dot(p, r / 3, 0);
            }
        }
    }
    for v in scene["vias"].as_array()? {
        let p = c.xy(pair(&v["xy"])?);
        let r = (v["size"].as_f64()? * c.scale * 0.5).round().clamp(3., 12.) as i32;
        c.dot(p, r, 5);
        c.dot(
            p,
            (r as f64 * v["drill"].as_f64()? / v["size"].as_f64()?).clamp(1., 10.) as i32,
            0,
        );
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
