//! The KiCad drawing sheet around a design. Schematics stay inside the frame of
//! their sheet, and a board lies in the middle of its own.
use super::{edit::Patches, *};

type Size = [f64; 2];
type Area = [[f64; 2]; 2];
/// Landscape sizes in millimetres. The first one that holds the drawing is used.
pub(super) const SHEETS: [(&str, Size); 5] = [
    ("A4", [297., 210.]),
    ("A3", [420., 297.]),
    ("A2", [594., 420.]),
    ("A1", [841., 594.]),
    ("A0", [1189., 841.]),
];
/// KiCad's frame is 10 mm from the paper edge. Keep the drawing off its line.
const FRAME: f64 = 12.;
/// The title block in the lower right corner, from the paper edge.
pub(super) const TITLE: Size = [120., 46.];
/// Pins stay on the 1.27 mm grid when a drawing is moved.
const GRID: f64 = 2.54;

fn size(paper: &Node) -> Size {
    let named = paper.arg(1);
    if named == "User" {
        return [2, 3].map(|i| paper.arg(i).parse().unwrap_or(0.));
    }
    let [w, h] = SHEETS
        .iter()
        .find(|s| s.0 == named)
        .map_or([279., 215.], |s| s.1);
    if paper.arg(2) == "portrait" {
        [h, w]
    } else {
        [w, h]
    }
}
/// The paper size of a schematic or board in millimetres.
pub(super) fn paper(n: &Node) -> Option<Size> {
    n.all("paper").next().map(size)
}
fn fits(areas: &[Area], [w, h]: Size, by: Size) -> bool {
    areas.iter().all(|[lo, hi]| {
        (0..2).all(|i| lo[i] + by[i] >= FRAME && hi[i] + by[i] <= [w, h][i] - FRAME)
            && !(hi[0] + by[0] > w - TITLE[0] && hi[1] + by[1] > h - TITLE[1])
    })
}
/// How far to move a drawing so that it lies in the middle of this sheet.
fn centred(areas: &[Area], sheet: Size) -> Option<Size> {
    let lo = [0, 1].map(|i| areas.iter().map(|a| a[0][i]).fold(f64::MAX, f64::min));
    let hi = [0, 1].map(|i| areas.iter().map(|a| a[1][i]).fold(f64::MIN, f64::max));
    // Low drawings go above the title block.
    [0., TITLE[1] - FRAME].into_iter().find_map(|up| {
        let to = [sheet[0] / 2., (sheet[1] - up) / 2.];
        let by = [0, 1].map(|i| ((to[i] - (lo[i] + hi[i]) / 2.) / GRID).round() * GRID);
        fits(areas, sheet, by).then_some(by)
    })
}
pub(super) fn shift(n: &Node, by: [i64; 2], patches: &mut Patches) -> Result<()> {
    if matches!(n.tag(), "at" | "xy" | "start" | "mid" | "end" | "center") && n.kids.len() > 2 {
        let p = pos(n)?;
        patches.push((
            n.kids[1].r.start..n.kids[2].r.end,
            edit::point([p[0] + by[0], p[1] + by[1]])?,
        ));
        return Ok(());
    }
    n.kids.iter().try_for_each(|k| shift(k, by, patches))
}

/// Keep a drawing on its sheet. One that fits stays as it is. Otherwise the sheet
/// grows, and a drawing that was only now started (`fresh`) moves to its middle.
/// The report says what changed.
pub fn keep_on_sheet(text: &str, fresh: bool) -> Result<(String, Value)> {
    let n = root(text)?;
    let (Some(old), Some(now)) = (n.all("paper").next(), paper(&n)) else {
        return Ok((text.to_owned(), Value::Null));
    };
    let areas = schematic::areas(text)?;
    if areas.is_empty() || fits(&areas, now, [0.; 2]) {
        return Ok((text.to_owned(), Value::Null));
    }
    let found = SHEETS.iter().find_map(|(name, sheet)| {
        let by = if fresh {
            centred(&areas, *sheet)
        } else {
            // Never a smaller sheet than the one the user chose.
            ((0..2).all(|i| sheet[i] >= now[i]) && fits(&areas, *sheet, [0.; 2])).then_some([0.; 2])
        };
        by.map(|by| (*name, by))
    });
    let Some((name, by)) = found else {
        return Ok((
            text.to_owned(),
            json!({"paper":old.arg(1),"outside":true,"message":"Parts of the drawing lie outside the frame of its sheet. Move them inside"}),
        ));
    };
    let by = by.map(|v| (v * 1e6).round() as i64);
    let mut patches = vec![(old.r.clone(), format!("(paper \"{name}\")"))];
    if by != [0, 0] {
        for k in &n.kids {
            if !matches!(k.tag(), "lib_symbols" | "title_block" | "paper") {
                shift(k, by, &mut patches)?;
            }
        }
    }
    let message = if by == [0, 0] {
        format!("The sheet is now {name}, so that the drawing fits inside its frame")
    } else {
        format!(
            "The drawing was moved by {} mm in x and {} mm in y to the middle of its {name} sheet. Read the new positions before you add to it",
            by[0] as f64 / 1e6,
            by[1] as f64 / 1e6
        )
    };
    Ok((
        edit::apply(text, patches)?,
        json!({"paper":name,"moved_nm":by,"message":message}),
    ))
}

/// Where the board of a new project starts, far enough from the frame of its sheet.
/// Projects made by 0.4.8 and older start at 10 mm.
const OLD: [&str; 3] = [r#"(paper "A4")"#, "(start 10 10)", "(end 110 80)"];
const NEW: [&str; 3] = [
    r#"(paper "User" 220 190)"#,
    "(start 60 60)",
    "(end 160 130)",
];
/// The Blank board with its outline in the middle of the sheet.
pub fn start_centred(blank: &str) -> Result<String> {
    let mut out = blank.to_owned();
    for (a, b) in OLD.iter().zip(NEW) {
        ensure!(out.matches(a).count() == 1, "unexpected Blank template");
        out = out.replace(a, b);
    }
    Ok(out)
}
/// The same text as the Blank template has, to recognise an untouched new board.
pub(super) fn as_blank(text: &str) -> String {
    if NEW.iter().all(|t| text.matches(t).count() == 1) {
        OLD.iter()
            .zip(NEW)
            .fold(text.to_owned(), |s, (a, b)| s.replace(b, a))
    } else {
        text.to_owned()
    }
}
/// A sheet with the same room on both sides of the outline.
fn around(n: &Node) -> Option<String> {
    let area = layout::outline_area(n).ok()?;
    // Not for boards that start at the frame, or their sheet would end there too.
    area.iter().all(|a| a[0] >= 40_000_000).then(|| {
        let [w, h] = area.map(|[lo, hi]| (lo + hi) as f64 / 1e6);
        format!("(paper \"User\" {w} {h})")
    })
}
/// Fit the sheet to the outline again after the outline changed. A sheet that the
/// user chose in KiCad stays.
pub fn centre_board(before: &str, after: &str) -> Result<String> {
    let was = root(before)?;
    let n = root(after)?;
    let own = |n: &Node| n.all("paper").next().map(|p| p.s.to_owned());
    if own(&was).is_none() || own(&was) != around(&was) {
        return Ok(after.to_owned());
    }
    match (n.all("paper").next(), around(&n)) {
        (Some(old), Some(new)) => edit::apply(after, vec![(old.r.clone(), new)]),
        _ => Ok(after.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sheet(points: &[[f64; 2]], paper: &str) -> String {
        let wires: String = points
            .iter()
            .map(|[x, y]| {
                format!(
                    "(wire (pts (xy {x} {y}) (xy {} {y})) (uuid \"w\"))\n",
                    x + 25.4
                )
            })
            .collect();
        format!(
            "(kicad_sch (version 20260306) (paper {paper})\n(lib_symbols (symbol \"A\" (at 1 1)))\n{wires})"
        )
    }
    fn all(text: &str) -> Vec<Area> {
        schematic::areas(text).unwrap()
    }
    #[test]
    fn a_drawing_stays_inside_its_sheet() -> Result<()> {
        // It fits: nothing changes, also when it is new.
        let good = sheet(&[[50.8, 50.8], [101.6, 101.6]], "\"A4\"");
        assert_eq!(keep_on_sheet(&good, true)?, (good.clone(), Value::Null));
        // Small but far away: moved to the middle of the same sheet, on the grid.
        let far = sheet(&[[508., 381.], [558.8, 431.8]], "\"A4\"");
        let (text, report) = keep_on_sheet(&far, true)?;
        assert_eq!(report["paper"], "A4");
        assert!(fits(&all(&text), [297., 210.], [0.; 2]));
        for v in report["moved_nm"].as_array().unwrap() {
            assert_eq!(v.as_i64().unwrap() % 2_540_000, 0);
        }
        assert!(
            text.contains("(at 1 1)"),
            "library symbols keep their origin"
        );
        // Left of the paper and too wide for A4.
        let (text, report) =
            keep_on_sheet(&sheet(&[[-101.6, -50.8], [203.2, 25.4]], "\"A4\""), true)?;
        assert_eq!(report["paper"], "A3");
        assert!(fits(&all(&text), [420., 297.], [0.; 2]));
        // Saved drawings are never moved. Their sheet grows, and never shrinks.
        let (text, report) =
            keep_on_sheet(&sheet(&[[50.8, 50.8], [304.8, 50.8]], "\"A4\""), false)?;
        assert_eq!(
            (&report["paper"], &report["moved_nm"]),
            (&json!("A3"), &json!([0, 0]))
        );
        assert!(text.contains("(xy 304.8 50.8)"));
        let portrait = sheet(&[[50.8, 50.8], [203.2, 50.8]], "\"A4\" portrait");
        assert_eq!(keep_on_sheet(&portrait, false)?.1["paper"], "A3");
        // Behind the title block.
        let low = sheet(&[[228.6, 185.42]], "\"A4\"");
        assert_eq!(keep_on_sheet(&low, false)?.1["paper"], "A3");
        // No sheet can hold it where it is.
        let left = sheet(&[[-50.8, 50.8]], "\"A4\"");
        let (text, report) = keep_on_sheet(&left, false)?;
        assert!(text == left && report["outside"] == true);
        Ok(())
    }
    #[test]
    fn a_new_board_is_in_the_middle() -> Result<()> {
        let blank = include_str!("../../../samples/Blank/Blank.kicad_pcb").replace('\r', "");
        let new = start_centred(&blank)?;
        assert_eq!(as_blank(&new), blank);
        assert_eq!(as_blank(&blank), blank);
        for size in [[30, 20], [100, 70], [160, 100]] {
            let options = BoardSize {
                width_nm: Some(size[0] * 1_000_000),
                height_nm: Some(size[1] * 1_000_000),
                ..Default::default()
            };
            let made = resize(&new, &options, &[], || Ok("id".into()))?;
            let made = centre_board(&new, &made)?;
            let n = root(&made)?;
            let area = layout::outline_area(&n)?;
            for (i, side) in paper(&n).unwrap().into_iter().enumerate() {
                assert_eq!((area[i][0] + area[i][1]) as f64 / 2e6, side / 2.);
                assert!(area[i][0] >= 40_000_000);
            }
        }
        // Another sheet is the user's choice, and old boards stay as they are.
        let a3 = new.replace(NEW[0], r#"(paper "A3")"#);
        assert_eq!(centre_board(&a3, &a3)?, a3);
        assert_eq!(centre_board(&blank, &blank)?, blank);
        Ok(())
    }
}
