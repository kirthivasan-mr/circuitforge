use circuitforge_core::board::{self, Placement};
use serde_json::json;

// A minimal library fixture keeps validation independent of a KiCad installation.
fn layout(count: usize, placements: &[Placement]) -> anyhow::Result<String> {
    let symbols = (0..count)
        .map(|i| {
            json!({
                "lib":"CircuitForge:Resistor","reference":format!("R{}",i+1),"value":"1k",
                "xy":[12_700_000*(1+i%10),12_700_000*(1+i/10)],"angle":0
            })
        })
        .collect::<Vec<_>>();
    let op = serde_json::from_value(json!({"file":"Blank.kicad_sch","symbols":symbols}))?;
    let mut serial = 0;
    let sch = board::schematic::edit(
        include_str!("../../samples/Blank/Blank.kicad_sch"),
        &op,
        "Blank",
        true,
        || {
            serial += 1;
            Ok(format!("00000000-0000-4000-8000-{serial:012}"))
        },
    )?;
    let scene = board::schematic::scene(&sch)?;
    let mut parts = String::new();
    let mut nets = [String::new(), String::new()];
    for s in scene["symbols"].as_array().unwrap() {
        let r = &s["ref"];
        parts.push_str(&format!(
            "(comp (ref {r})(libsource (lib CircuitForge)(part Resistor))(tstamps {}))",
            s["id"]
        ));
        for (i, net) in nets.iter_mut().enumerate() {
            net.push_str(&format!("(node (ref {r})(pin {}))", i + 1));
        }
    }
    let netlist = format!(
        "(export (version E)(design (sheet (name /)))(components {parts})(nets (net (name A){})(net (name B){})))",
        nets[0], nets[1]
    );
    board::populate(
        include_str!("../../samples/Blank/Blank.kicad_pcb"),
        &sch,
        &netlist,
        placements,
        |name| {
            Ok(format!(
                r#"(footprint "{}" (layer "F.Cu")
      (property "Reference" "REF**" (at 0 -3))
      (property "Value" "R" (at 0 3))
      (fp_rect (start -1 -2) (end 9 2) (layer "F.CrtYd"))
      (pad "1" thru_hole rect (at 0 0) (size 1 1))
      (pad "2" thru_hole oval (at 7.62 0 90) (size 1 2)))"#,
                name.split_once(':').unwrap().1
            ))
        },
        str::to_owned,
    )
}

fn pose(r: &str, x: i64, y: i64, rotation: u16) -> Placement {
    Placement {
        edge: None,
        reference: r.into(),
        x_nm: x * 1_000_000,
        y_nm: y * 1_000_000,
        rotation,
    }
}

#[test]
fn rejects_invalid_placements() {
    for (expected, poses) in [
        ("unknown", vec![pose("R3", 30, 30, 0)]),
        (
            "duplicate",
            vec![pose("R1", 30, 30, 0), pose("R1", 60, 60, 0)],
        ),
        ("invalid rotation", vec![pose("R1", 30, 30, 45)]),
        (
            "grid",
            vec![Placement {
                x_nm: 30_000_001,
                ..pose("R1", 30, 30, 0)
            }],
        ),
        ("off-board", vec![pose("R1", 102, 40, 0)]),
        ("off-board", vec![pose("R1", 30, 18, 90)]),
        ("overlapping", vec![pose("R1", 40, 23, 0)]),
        (
            "overlapping",
            vec![pose("R1", 30, 30, 90), pose("R2", 31, 22, 0)],
        ),
    ] {
        let err = layout(2, &poses).unwrap_err().to_string();
        assert!(err.contains(expected), "{err}");
    }
}

#[test]
fn deterministic_overrides_preserve_unlisted_parts() -> anyhow::Result<()> {
    let mut poses = [pose("R1", 30, 40, 90), pose("R3", 80, 50, 270)];
    let pcb = layout(3, &poses)?;
    poses.reverse();
    assert_eq!(pcb, layout(3, &poses)?);
    let fps = &board::pads(&pcb)?["footprints"];
    assert_eq!(fps[1], board::pads(&layout(3, &[])?)?["footprints"][1]);
    assert_eq!(fps[0]["pads"][1]["xy_nm"], json!([30000000, 32380000]));
    assert_eq!(fps[2]["pads"][1]["xy_nm"], json!([80000000, 57620000]));
    assert!(pcb.contains("(at 7.62 0 -180.000000)"));
    Ok(())
}

#[test]
fn forty_parts_fit_and_a_full_board_is_reported() -> anyhow::Result<()> {
    let pcb = layout(40, &[])?;
    assert_eq!(
        board::pads(&pcb)?["footprints"].as_array().unwrap().len(),
        40
    );
    assert_eq!(pcb, layout(40, &[])?);
    // More than the slots of the blank area hold.
    let message = layout(160, &[]).unwrap_err().to_string();
    assert!(message.contains("larger board"), "{message}");
    let message = layout(201, &[]).unwrap_err().to_string();
    assert!(message.contains("1 to 200 symbols"), "{message}");
    Ok(())
}

#[test]
fn reports_every_unconnected_pin() {
    let message = layout(1, &[]).unwrap_err().to_string();
    assert!(
        message.contains("R1.1") && message.contains("R1.2") && message.contains("no_connect"),
        "{message}"
    );
}
