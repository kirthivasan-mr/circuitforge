use circuitforge_core::{board, policy};
use serde_json::{Value, json};
const BOARD: &str = include_str!("../../samples/Probe/Probe.kicad_pcb");
const ID: &str = "fab121a0-b910-4a46-bb27-60a4e2788013";
#[test]
fn exact_patch() {
    let input = BOARD.replace("(general", "(future \"(quoted) \\\" hi\") (general");
    let output = board::translate(&input, ID, [30000000, 28000000]).unwrap();
    assert_eq!(output, input.replace("(at 20 28)", "(at 30.000000 28)"));
    assert_eq!(
        board::inspect(&output).unwrap()["edge_bbox_size_nm"],
        json!([40000000, 25000000])
    );
}
#[test]
fn reject_unsupported() {
    for input in [
        BOARD.replace("(at 20 28)", "(locked yes) (at 20 28)"),
        BOARD.replace("fab121a0-b910-4a46-bb27-60a4e2788011", ID),
        BOARD.replace(
            "(footprint \"Probe:Contact\" (layer \"F.Cu\")",
            "(footprint \"Probe:Contact\" (layer \"In1.Cu\")",
        ),
        BOARD[..BOARD.len() / 2].to_string(),
    ] {
        assert!(board::translate(&input, ID, [1, 2]).is_err())
    }
}
#[test]
fn arc_bounds_include_extrema() {
    let b = r#"(kicad_pcb (gr_arc (start 5 0) (mid 3 4) (end -5 0) (layer "Edge.Cuts")))"#;
    assert_eq!(
        board::inspect(b).unwrap()["edge_bbox_size_nm"],
        json!([10000000, 5000000])
    );
}
fn report(errors: Value) -> Value {
    json!({"$schema":"https://schemas.kicad.org/drc.v1.json","kicad_version":"10.0.8","source":"test","ignored_checks":[],"coordinate_units":"mm","included_severities":["error"],"violations":errors,"unconnected_items":[],"schematic_parity":[]})
}
#[test]
fn changed_errors() {
    let e = json!({"type":"clearance","severity":"error","items":[{"uuid":"a"}],"description":"0.2 mm"});
    let base = report(json!([e]));
    assert_eq!(policy::compare(&base, &base).unwrap()["allowed"], true);
    for changed in [
        json!([e, e]),
        json!([{"type":"clearance","severity":"error","items":[{"uuid":"b"}]}]),
        json!([{"type":"clearance","severity":"error","items":[{"uuid":"a"}],"description":"0.1 mm"}]),
    ] {
        assert_eq!(
            policy::compare(&base, &report(changed)).unwrap()["allowed"],
            false
        );
    }
    assert!(policy::compare(&base, &Value::Null).is_err());
}

#[test]
fn endpoint_order_and_context() {
    let issue = json!({"type":"clearance","severity":"error","items":[{"uuid":"a"},{"uuid":"b"}],"description":"0.20 mm"});
    let a = report(json!([issue]));
    let mut b = a.clone();
    b["violations"][0]["items"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert_eq!(policy::compare(&a, &b).unwrap()["allowed"], true);
    b["violations"][0]["items"][0]["uuid"] = json!("c");
    assert_eq!(policy::compare(&a, &b).unwrap()["allowed"], false);
    for field in [
        "kicad_version",
        "source",
        "ignored_checks",
        "included_severities",
        "coordinate_units",
        "violations",
    ] {
        let mut changed = a.clone();
        changed[field] = Value::Null;
        assert!(policy::compare(&a, &changed).is_err());
    }
}
#[test]
fn scene_and_outline_guard() {
    let s = board::scene(BOARD).unwrap();
    assert_eq!(s["parts"][ID]["pads"][0]["size"], json!([2.0, 2.0]));
    assert_eq!(s["tracks"][0]["net"], "SIGNAL");
    let edged = BOARD.replace(
        "(at 20 28)",
        r#"(at 20 28) (fp_line (start 0 0)(end 2 0)(layer "Edge.Cuts"))"#,
    );
    assert!(board::translate(&edged, ID, [1, 2]).is_err());
}

#[test]
fn quarter_turn_preserves_pad_locations_and_rotates_board_angles() {
    let board = BOARD
        .replace("(at 20 28)", "(at 20 28 90)")
        .replace("(at 0 0) (size 2 2)", "(at -1.5 0 90) (size 2 1)");
    let result = board::edit_pcb(
        &board,
        &[(ID, [20000000, 28000000], 1)],
        &[],
        &[],
        || unreachable!(),
    )
    .unwrap();
    let scene = board::scene(&result).unwrap();
    assert_eq!(scene["parts"][ID]["pads"][0]["angle"], -180.);
    assert_eq!(scene["parts"][ID]["pads"][0]["xy"], json!([-1.5, 0.]));
    assert_eq!(result.matches("(at 0 -2 90.000000)").count(), 1);
    assert_eq!(result.matches("(at -1.5 0 90)").count(), 2);
    assert!(
        board::edit_pcb(
            &board,
            &[(ID, [20000000, 28000000], 4)],
            &[],
            &[],
            || unreachable!()
        )
        .is_err()
    );
}
#[test]
fn routes_require_known_nets_layers_and_nonzero_segments() {
    let mut route = board::Route {
        vias: vec![],
        net: "SIGNAL".into(),
        layer: "F.Cu".into(),
        points: vec![[20_000_000, 18_000_000], [30_000_000, 18_000_000]],
        width_nm: 250_000,
    };
    let apply = |r: &board::Route| {
        board::edit_pcb(BOARD, &[], std::slice::from_ref(r), &[], || Ok(ID.into()))
    };
    let out = apply(&route).unwrap();
    assert_eq!(board::inspect(&out).unwrap()["tracks"], 2);
    route.net = "absent".into();
    assert!(apply(&route).is_err());
    route.net = "SIGNAL".into();
    route.layer = "Edge.Cuts".into();
    assert!(apply(&route).is_err());
    route.layer = "F.Cu".into();
    route.points[1] = route.points[0];
    assert!(apply(&route).is_err());
}
#[test]
fn sheet_round_trip_and_protected_edits() {
    use board::schematic::*;
    let text = include_str!("../../samples/Blank/Blank.kicad_sch");
    let mut edit = SheetEdit {
        file: "Blank.kicad_sch".into(),
        symbols: vec![SymbolEdit {
            any_package: false,
            id: None,
            lib: "CircuitForge:Resistor".into(),
            reference: "R1".into(),
            value: Some("10k".into()),
            value_si: None,
            symbol_unit: None,
            footprint: None,
            alternates: Default::default(),
            unit: None,
            properties: Default::default(),
            xy: [10_000_000, 10_000_000],
            angle: 90,
        }],
        wires: vec![[[0, 10], [100, 10]]],
        remove: vec![],
        junctions: vec![],
        ..Default::default()
    };
    let mut n = 0;
    let mut run = |s: &str, op: &SheetEdit| {
        board::schematic::edit(s, op, "Blank", true, || {
            n += 1;
            Ok(format!("aaaaaaaa-aaaa-4000-bbbb-{n:012}"))
        })
    };
    let saved = run(text, &edit).unwrap();
    let d = scene(&saved).unwrap();
    assert_eq!(d["defs"][0]["pins"].as_array().unwrap().len(), 2);
    assert_eq!(d["symbols"][0]["angle"], 90.);
    assert!(run(&saved, &edit).is_err());
    let sym = &mut edit.symbols[0];
    sym.id = Some(d["symbols"][0]["id"].as_str().unwrap().into());
    sym.xy = [12_000_000, 15_000_000];
    sym.value = Some("4k7".into());
    sym.properties.insert("Power".into(), "0.25W".into());
    edit.wires.clear();
    edit.remove
        .push(d["wires"][0]["id"].as_str().unwrap().into());
    let result = scene(&run(&saved, &edit).unwrap()).unwrap();
    assert_eq!(result["symbols"][0]["xy"], json!([12., 15.]));
    assert_eq!(result["symbols"][0]["value"], "4.7k");
    assert_eq!(result["symbols"][0]["properties"]["Power"], "250mW");
    assert_eq!(result["wires"], json!([]));
    edit.remove.push(edit.symbols[0].id.clone().unwrap());
    assert!(run(&saved, &edit).is_err());
}
#[test]
fn junctions_join_split_tees_but_never_crossings() {
    use board::schematic::*;
    let text = include_str!("../../samples/Blank/Blank.kicad_sch");
    const M: i64 = 2_540_000;
    let mut n = 0;
    let mut run = |wires: Vec<[[i64; 2]; 2]>, junctions: Vec<[i64; 2]>| {
        let op = SheetEdit {
            file: "Blank.kicad_sch".into(),
            symbols: vec![],
            wires,
            remove: vec![],
            junctions,
            ..Default::default()
        };
        edit(text, &op, "Blank", true, || {
            n += 1;
            Ok(format!("aaaaaaaa-aaaa-4000-bbbb-{n:012}"))
        })
    };
    // A tee split at its branch point gets one junction.
    let tee = vec![[[0, 0], [M, 0]], [[M, 0], [2 * M, 0]], [[M, 0], [M, M]]];
    let out = run(tee.clone(), vec![[M, 0]]).unwrap();
    let d = scene(&out).unwrap();
    let joined = d["annotations"].as_array().unwrap();
    assert_eq!(joined.iter().filter(|a| a["kind"] == "junction").count(), 1);
    assert_eq!(d["wires"].as_array().unwrap().len(), 3);
    // Unsplit tee: the branch ends on an interior point, so a junction
    // there would also join the through wire's interior. Refuse it.
    let unsplit = vec![[[0, 0], [2 * M, 0]], [[M, 0], [M, M]]];
    assert!(run(unsplit, vec![[M, 0]]).is_err());
    // A crossing stays unjoined.
    let cross = vec![[[0, 0], [2 * M, 0]], [[M, -M], [M, M]]];
    assert!(run(cross.clone(), vec![[M, 0]]).is_err());
    assert!(run(cross, vec![]).is_ok());
    // A plain corner is not a junction, and junctions are not duplicated.
    assert!(run(vec![[[0, 0], [M, 0]], [[M, 0], [M, M]]], vec![[M, 0]]).is_err());
    assert!(run(tee.clone(), vec![[M, 0], [M, 0]]).is_err());
    // Removing a junction: allowed once it joins two ends, refused while it
    // still joins a tee or a wire passes through it.
    let joint = d["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "junction")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let wire_ids = |d: &serde_json::Value| -> Vec<String> {
        d["wires"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w["id"].as_str().unwrap().into())
            .collect()
    };
    let ids = wire_ids(&d);
    let remove = |remove: Vec<String>, wires: Vec<[[i64; 2]; 2]>| {
        let op = SheetEdit {
            file: "Blank.kicad_sch".into(),
            symbols: vec![],
            wires,
            remove,
            junctions: vec![],
            ..Default::default()
        };
        edit(&out, &op, "Blank", true, || {
            Ok("cccccccc-aaaa-4000-bbbb-000000000001".into())
        })
    };
    assert!(remove(vec![joint.clone()], vec![]).is_err());
    // Merge the two halves back into one wire through the junction: refused.
    let through = vec![[[0, 0], [2 * M, 0]]];
    assert!(
        remove(
            vec![joint.clone(), ids[0].clone(), ids[1].clone()],
            through.clone()
        )
        .is_err()
    );
    // Drop the branch: two ends remain, so the junction may go.
    let pruned = remove(vec![joint.clone(), ids[2].clone()], vec![]).unwrap();
    assert!(!pruned.contains("(junction"));
    assert!(remove(vec![joint.clone(), joint], vec![]).is_err());
    assert!(interior([0, 0], [2 * M, 0], [M, 0]));
    assert!(!interior([0, 0], [2 * M, 0], [0, 0]));
    assert!(!interior([0, 0], [2 * M, 0], [M, 1]));
}
#[test]
fn erc_requires_sheet_identity_and_error_multiplicity() {
    let issue = json!({"type":"pin_not_connected","severity":"error","items":[]});
    let mut a = report(json!([]));
    a["$schema"] = json!("https://schemas.kicad.org/erc.v1.json");
    a["sheets"] = json!([{"uuid_path":"/a","violations":[issue]}]);
    assert_eq!(policy::compare_erc(&a, &a).unwrap()["allowed"], true);
    let mut b = a.clone();
    b["sheets"][0]["violations"] = json!([issue, issue]);
    assert_eq!(policy::compare_erc(&a, &b).unwrap()["allowed"], false);
    b["sheets"][0]["uuid_path"] = json!("/b");
    assert!(policy::compare_erc(&a, &b).is_err());
}

#[test]
fn named_pins_and_resolved_polarity() {
    let lib = board::schematic::placeable().unwrap();
    assert_eq!(lib.len(), 15);
    for d in lib {
        for pins in d["pins_by_angle"].as_object().unwrap().values() {
            assert!(pins.as_array().unwrap().iter().all(|p| p["name"] != "~"));
            match d["lib"].as_str().unwrap() {
                "CircuitForge:LED" | "CircuitForge:Diode" => assert_eq!(
                    (&pins[0]["name"], &pins[1]["name"]),
                    (&json!("K"), &json!("A"))
                ),
                "CircuitForge:Battery" | "CircuitForge:Polarized_Capacitor" => assert_eq!(
                    (&pins[0]["name"], &pins[1]["name"]),
                    (&json!("+"), &json!("-"))
                ),
                _ => (),
            }
        }
    }
    let s = "(export (version E) (design (sheet (name /))) (components
        (comp (ref BT1) (libsource (lib CircuitForge) (part Battery)))
        (comp (ref R1) (libsource (lib CircuitForge) (part Resistor)))
        (comp (ref D1) (libsource (lib CircuitForge) (part LED)))
        (comp (ref C1) (libsource (lib CircuitForge) (part Polarized_Capacitor))))
        (nets (net (node (ref BT1)(pin 1))(node (ref R1)(pin 1))(node (ref C1)(pin 2)))
        (net (node (ref R1)(pin 2))(node (ref D1)(pin 1)))
        (net (node (ref D1)(pin 2))(node (ref BT1)(pin 2))(node (ref C1)(pin 1)))))";
    assert_eq!(board::resolved(s).unwrap().polarity().len(), 2);
    let installed = s
        .replace("lib CircuitForge", "lib Device")
        .replace("part Resistor", "part R")
        .replace("part Polarized_Capacitor", "part C_Polarized")
        .replace("D1)(pin 1)", "D1)(pin 5)(pinfunction K)")
        .replace("D1)(pin 2)", "D1)(pin 3)(pinfunction A)");
    assert_eq!(board::resolved(&installed).unwrap().polarity().len(), 2);
    let swapped = s
        .replace("BT1)(pin 1", "BT1)(pin x")
        .replace("BT1)(pin 2", "BT1)(pin 1")
        .replace("BT1)(pin x", "BT1)(pin 2");
    assert!(board::resolved(&swapped).unwrap().polarity().is_empty());
    assert!(
        board::resolved(&s.replace("(part Battery)", "(part Header_2)"))
            .unwrap()
            .polarity()
            .is_empty()
    );
}

#[test]
fn through_vias_switch_layers_in_order_and_preserve_the_net() {
    use board::{Route, Via};
    let via = |point| Via {
        point,
        size_nm: 800_000,
        drill_nm: 400_000,
        to: None,
    };
    let mut route = Route {
        net: "SIGNAL".into(),
        layer: "B.Cu".into(),
        width_nm: 250_000,
        points: vec![
            [20_000_000, 18_000_000],
            [25_000_000, 18_000_000],
            [25_000_000, 21_000_000],
            [40_000_000, 21_000_000],
        ],
        vias: vec![via(1), via(2)],
    };
    let apply = |r: &Route| {
        let mut i = 0;
        board::edit_pcb(BOARD, &[], std::slice::from_ref(r), &[], || {
            i += 1;
            Ok(format!("00000000-0000-4000-8000-{i:012}"))
        })
    };
    let output = apply(&route).unwrap();
    let scene = board::scene(&output).unwrap();
    assert_eq!(scene["vias"].as_array().unwrap().len(), 2);
    assert_ne!(scene["vias"][0]["id"], scene["vias"][1]["id"]);
    for (i, layer) in ["B.Cu", "F.Cu", "B.Cu"].iter().enumerate() {
        assert_eq!(scene["tracks"][i + 1]["layer"], *layer);
        assert_eq!(scene["tracks"][i + 1]["net"], "SIGNAL");
    }
    for (i, via) in scene["vias"].as_array().unwrap().iter().enumerate() {
        assert_eq!(via["xy"], scene["tracks"][i + 1]["points"][1]);
        assert_eq!(via["xy"], scene["tracks"][i + 2]["points"][0]);
        assert_eq!(via["layers"], json!(["F.Cu", "B.Cu"]));
        assert_eq!(via["net"], "SIGNAL");
        assert_eq!(via["drill"], 0.4);
    }
    assert!(route.feedback(0).is_empty());
    for bad in [
        vec![via(0)],
        vec![via(4)],
        vec![via(1), via(1)],
        vec![via(2), via(1)],
        vec![Via {
            drill_nm: 0,
            ..via(1)
        }],
        vec![Via {
            size_nm: 400_000,
            ..via(1)
        }],
        vec![Via {
            size_nm: 10_000_001,
            ..via(1)
        }],
    ] {
        route.vias = bad;
        assert!(apply(&route).is_err());
    }
    // A via on the last point ends the route there.
    route.vias = vec![via(3)];
    let scene = board::scene(&apply(&route).unwrap()).unwrap();
    assert_eq!(scene["vias"][0]["xy"], json!([40.0, 21.0]));
    assert!(
        scene["tracks"].as_array().unwrap()[1..]
            .iter()
            .all(|t| t["layer"] == "B.Cu")
    );
    route.vias.clear();
    let warnings = route.feedback(2);
    assert_eq!(warnings.len(), 2);
    assert_eq!(warnings[0]["route"], 2);
    assert_eq!(warnings[0]["point"], 1);
    assert_eq!(warnings[0]["kind"], "sharp_bend");
    assert_eq!(
        warnings[0]["suggested_replacement_nm"],
        json!([[24500000, 18000000], [25000000, 18500000]])
    );
    route.points = vec![[0, 0], [10, 0], [20, 10], [20, 20]];
    assert!(route.feedback(0).is_empty());
    route.points[3] = [25, 20];
    assert_eq!(route.feedback(0)[0]["kind"], "off_45_segment");
}

fn zone(net: &str, outline: &[[i64; 2]]) -> board::Zone {
    serde_json::from_value(
        json!({"net":net,"layer":"F.Cu","outline":outline,"clearance_nm":300000}),
    )
    .unwrap()
}
const PLANE: [[i64; 2]; 4] = [
    [12_000_000, 12_000_000],
    [48_000_000, 12_000_000],
    [48_000_000, 33_000_000],
    [12_000_000, 33_000_000],
];

#[test]
fn zones_write_named_net_settings_and_reject_bad_outlines() {
    let mut z = zone("SIGNAL", &PLANE);
    let write = |zs: &[board::Zone]| board::edit_pcb(BOARD, &[], &[], zs, || Ok(ID.into()));
    let out = write(std::slice::from_ref(&z)).unwrap();
    assert!(out.contains(
        "(zone (net 1) (net_name \"SIGNAL\") (layer \"F.Cu\") (uuid \"fab121a0-b910-4a46-bb27-60a4e2788013\") (hatch edge 0.5) (priority 0) (connect_pads (clearance 0.300000)) (min_thickness 0.250000)"
    ));
    assert!(out.contains(
        "(thermal_gap 0.500000) (thermal_bridge_width 0.500000) (island_removal_mode 0))"
    ));
    assert_eq!(board::inspect(&out).unwrap()["zones"], 1);
    let scene = board::scene(&out).unwrap();
    assert_eq!(scene["zone_outlines"][0]["net"], "SIGNAL");
    assert_eq!(scene["zone_outlines"][0]["filled"], false);
    assert_eq!(
        scene["zone_outlines"][0]["points"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let info = &board::zones(&out).unwrap()[0];
    assert_eq!(info["pad_connection"], "thermal");
    assert_eq!(info["fill"]["polygons"], 0);

    z.pad_connection = board::PadConnection::Solid;
    z.islands = board::Islands::Keep;
    assert!(write(std::slice::from_ref(&z)).is_err());
    z.islands = board::Islands::Remove;
    z.name = Some("GND plane".into());
    let out = write(std::slice::from_ref(&z)).unwrap();
    assert!(out.contains("(name \"GND plane\")") && out.contains("(connect_pads yes (clearance"));
    assert!(out.contains("(island_removal_mode 0)"));

    let bad = |f: &dyn Fn(&mut board::Zone)| {
        let mut z = zone("SIGNAL", &PLANE);
        f(&mut z);
        write(&[z]).unwrap_err().to_string()
    };
    assert!(bad(&|z| z.net = "absent".into()).contains("unknown zone net"));
    assert!(bad(&|z| z.net = String::new()).contains("zone net"));
    assert!(bad(&|z| z.layer = "Edge.Cuts".into()).contains("layer"));
    assert!(bad(&|z| z.outline.truncate(2)).contains("3 to 256"));
    assert!(bad(&|z| z.outline.swap(1, 2)).contains("crosses itself"));
    assert!(bad(&|z| z.outline[1] = z.outline[0]).contains("repeats"));
    assert!(bad(&|z| z.outline = vec![[0, 0], [50_000, 0], [50_000, 50_000]]).contains("area"));
    assert!(bad(&|z| z.clearance_nm = -1).contains("clearance"));
    assert!(bad(&|z| z.min_thickness_nm = 1000).contains("minimum width"));
    assert!(bad(&|z| z.thermal_bridge_nm = 0).contains("thermal"));
    assert!(bad(&|z| z.priority = 101).contains("priority"));
    assert!(bad(&|z| z.name = Some("a\"b".into())).contains("name"));

    // Equal-priority overlap of two nets is a short in waiting; priority or a
    // gap between outlines resolves it. The same net may overlap.
    let other = BOARD.replace(
        "(net 1 \"SIGNAL\")\n",
        "(net 1 \"SIGNAL\") (net 2 \"GND\")\n",
    );
    let two = |a: board::Zone, b: board::Zone| {
        board::edit_pcb(&other, &[], &[], &[a, b], || Ok(ID.into()))
    };
    let shifted: Vec<_> = PLANE.iter().map(|p| [p[0] + 20_000_000, p[1]]).collect();
    let away: Vec<_> = PLANE.iter().map(|p| [p[0] + 40_000_000, p[1]]).collect();
    assert!(
        two(zone("SIGNAL", &PLANE), zone("GND", &shifted))
            .unwrap_err()
            .to_string()
            .contains("overlap")
    );
    let mut high = zone("GND", &shifted);
    high.priority = 1;
    assert!(two(zone("SIGNAL", &PLANE), high).is_ok());
    assert!(two(zone("SIGNAL", &PLANE), zone("GND", &away)).is_ok());
    assert!(two(zone("SIGNAL", &PLANE), zone("SIGNAL", &shifted)).is_ok());
    let inner: Vec<_> = PLANE
        .iter()
        .map(|p| [(p[0] + 30_000_000) / 2, (p[1] + 22_500_000) / 2])
        .collect();
    assert!(two(zone("SIGNAL", &PLANE), zone("GND", &inner)).is_err());
}

#[test]
fn refill_copies_kicad_fill_by_uuid_only() {
    let z = zone("SIGNAL", &PLANE);
    let ours = board::edit_pcb(BOARD, &[], &[], &[z], || Ok(ID.into())).unwrap();
    // KiCad 10 saves `(net "NAME")`, tabs and a newer version; only the fill moves.
    let kicad = format!(
        "(kicad_pcb\n\t(version 20260206)\n\t(zone\n\t\t(net \"SIGNAL\")\n\t\t(uuid \"{ID}\")\n\t\t(fill yes)\n\t\t(filled_polygon\n\t\t\t(layer \"F.Cu\")\n\t\t\t(pts (xy 15 15) (xy 25 15) (xy 25 25) (xy 15 25))\n\t\t)\n\t\t(filled_polygon\n\t\t\t(layer \"F.Cu\")\n\t\t\t(island yes)\n\t\t\t(pts (xy 40 15) (xy 45 15) (xy 45 20))\n\t\t)\n\t)\n)"
    );
    let filled = board::refill(&ours, &kicad).unwrap();
    assert!(filled.starts_with("(kicad_pcb (version 20241229)"));
    assert_eq!(filled.matches("(filled_polygon").count(), 2);
    let info = &board::zones(&filled).unwrap()[0];
    assert_eq!(info["fill"]["polygons"], 2);
    assert_eq!(info["fill"]["islands"], 1);
    assert_eq!(info["fill"]["area_mm2"], 112.5);
    // The first region touches the SIGNAL track at y=18 and the TP1 pad.
    assert_eq!(info["fill"]["regions"][0]["connected"], true);
    assert_eq!(info["fill"]["unconnected"], 0);
    let scene = board::scene(&filled).unwrap();
    assert_eq!(scene["zones"].as_array().unwrap().len(), 2);
    assert_eq!(scene["zones"][1]["island"], true);
    assert_eq!(scene["zones"][0]["net"], "SIGNAL");
    // Refilling again replaces rather than appends.
    assert_eq!(board::refill(&filled, &kicad).unwrap(), filled);
    // Mismatched or missing zones are refused.
    assert!(board::refill(&ours, &kicad.replace(ID, "other")).is_err());
    assert!(board::refill(&ours, &kicad.replace("(net \"SIGNAL\")", "(net \"GND\")")).is_err());
    assert!(board::refill(BOARD, &kicad).is_err());
}

#[test]
fn connect_places_and_wires_pins_in_one_edit() {
    use board::schematic::*;
    use board::wiring::Link;
    let text = include_str!("../../samples/Blank/Blank.kicad_sch");
    const M: i64 = 1_270_000;
    let part = |r: &str, lib: &str, x: i64| SymbolEdit {
        any_package: false,
        id: None,
        lib: lib.into(),
        reference: r.into(),
        value: Some(if r == "R1" {
            "330".into()
        } else {
            "Red".into()
        }),
        value_si: None,
        symbol_unit: None,
        footprint: None,
        alternates: Default::default(),
        unit: None,
        properties: Default::default(),
        xy: [x * M, 40 * M],
        angle: 0,
    };
    let link = |from: &str, to: &str| Link {
        from: from.into(),
        to: to.into(),
        via: vec![],
    };
    let mut n = 0;
    let mut run = |op: &SheetEdit, s: &str| {
        edit(s, op, "Blank", true, || {
            n += 1;
            Ok(format!("aaaaaaaa-aaaa-4000-bbbb-{n:012}"))
        })
    };
    let op = SheetEdit {
        file: "Blank.kicad_sch".into(),
        symbols: vec![
            part("R1", "CircuitForge:Resistor", 40),
            part("D1", "CircuitForge:LED", 60),
        ],
        connect: vec![link("R1.2", "D1.A")],
        ..Default::default()
    };
    // The straight route to the anode crosses the cathode pin: refused.
    let e = run(&op, text).unwrap_err().to_string();
    assert!(e.contains("passes over pin D1.1"), "{e}");
    let op = SheetEdit {
        connect: vec![link("R1.2", "D1.K")],
        ..op
    };
    let out = run(&op, text).unwrap();
    let d = scene(&out).unwrap();
    let pin = |r: &str, k: &str| -> serde_json::Value {
        d["symbols"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["ref"] == r)
            .unwrap()["pins"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["number"] == k || p["name"] == k)
            .unwrap()["xy_nm"]
            .clone()
    };
    let ends: Vec<serde_json::Value> = d["wires"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|w| w["points"].as_array().unwrap().clone())
        .map(|p| {
            serde_json::json!([
                (p[0].as_f64().unwrap() * 1e6).round() as i64,
                (p[1].as_f64().unwrap() * 1e6).round() as i64
            ])
        })
        .collect();
    assert!(ends.contains(&pin("R1", "2")) && ends.contains(&pin("D1", "K")));
    // A branch from mid-wire splits the saved wire and adds one junction.
    let w = &d["wires"].as_array().unwrap()[0]["points"];
    let [a, b] = [0, 1].map(|i| [0, 1].map(|k| (w[i][k].as_f64().unwrap() * 1e6).round() as i64));
    let mid = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
    let branch = SheetEdit {
        file: "Blank.kicad_sch".into(),
        paths: vec![vec![mid, [mid[0], mid[1] + 4 * M]]],
        ..Default::default()
    };
    let wires_before = d["wires"].as_array().unwrap().len();
    let out = run(&branch, &out).unwrap();
    let d = scene(&out).unwrap();
    assert_eq!(d["wires"].as_array().unwrap().len(), wires_before + 2);
    let joints = d["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["kind"] == "junction")
        .count();
    assert_eq!(joints, 1);
    // Unknown pins are refused.
    let bad = SheetEdit {
        file: "Blank.kicad_sch".into(),
        connect: vec![link("R1.9", "D1.K")],
        ..Default::default()
    };
    assert!(run(&bad, &out).is_err());
}

#[test]
fn labels_and_no_connect_resolve_on_pins() {
    use board::schematic::*;
    let text = include_str!("../../samples/Blank/Blank.kicad_sch");
    const M: i64 = 1_270_000;
    let part = |r: &str, x: i64| SymbolEdit {
        any_package: false,
        id: None,
        lib: "CircuitForge:Resistor".into(),
        reference: r.into(),
        value: Some("10k".into()),
        value_si: None,
        symbol_unit: None,
        footprint: None,
        alternates: Default::default(),
        unit: None,
        properties: Default::default(),
        xy: [x * M, 40 * M],
        angle: 0,
    };
    let label = |pin: &str, text: &str| PinLabel {
        pin: pin.into(),
        text: text.into(),
    };
    let mut n = 0;
    let mut run = |op: &SheetEdit, s: &str| {
        edit(s, op, "Blank", true, || {
            n += 1;
            Ok(format!("aaaaaaaa-aaaa-4000-cccc-{n:012}"))
        })
    };
    let op = SheetEdit {
        file: "Blank.kicad_sch".into(),
        symbols: vec![part("R1", 40), part("R2", 60)],
        labels: vec![label("R1.2", "SIG"), label("R2.1", "SIG")],
        no_connect: vec!["R2.2".into()],
        ..Default::default()
    };
    let out = run(&op, text).unwrap();
    assert_eq!(out.matches("(label \"SIG\"").count(), 2);
    assert_eq!(out.matches("(no_connect").count(), 1);
    assert!(!out.contains("(wire"));
    // Unknown pins, a label on a flagged pin and bad text are refused.
    for bad in [
        SheetEdit {
            labels: vec![label("R9.1", "X")],
            ..SheetEdit {
                file: op.file.clone(),
                symbols: vec![part("R1", 40)],
                ..Default::default()
            }
        },
        SheetEdit {
            labels: vec![label("R1.1", "X")],
            no_connect: vec!["R1.1".into()],
            ..SheetEdit {
                file: op.file.clone(),
                symbols: vec![part("R1", 40)],
                ..Default::default()
            }
        },
        SheetEdit {
            labels: vec![label("R1.1", "a\"b")],
            ..SheetEdit {
                file: op.file.clone(),
                symbols: vec![part("R1", 40)],
                ..Default::default()
            }
        },
    ] {
        assert!(run(&bad, text).is_err());
    }
}

#[test]
fn copper_edits_change_only_the_named_items() {
    use board::{CopperEdit, TrackEdit, ViaEdit, edit_copper};
    const TRACK: &str = "b1d70020-1111-4000-b222-abcdef012345";
    let apply = |src: &str, e: &CopperEdit| {
        let mut i = 0;
        edit_copper(src, e, || {
            i += 1;
            Ok(format!("00000000-0000-4000-8000-{i:012}"))
        })
    };
    let add = CopperEdit {
        tracks: vec![
            TrackEdit {
                id: Some(TRACK.into()),
                points: Some([[20_000_000, 18_000_000], [30_000_000, 18_000_000]]),
                width_nm: Some(250_000),
                ..Default::default()
            },
            TrackEdit {
                net: Some("SIGNAL".into()),
                layer: Some("B.Cu".into()),
                width_nm: Some(200_000),
                points: Some([[30_000_000, 18_000_000], [40_000_000, 18_000_000]]),
                ..Default::default()
            },
        ],
        vias: vec![ViaEdit {
            net: Some("SIGNAL".into()),
            xy_nm: Some([30_000_000, 18_000_000]),
            size_nm: Some(600_000),
            drill_nm: Some(300_000),
            ..Default::default()
        }],
        ..Default::default()
    };
    let one = apply(BOARD, &add).unwrap();
    // The saved track keeps its position in the file, net, layer and UUID.
    assert!(one.contains(&format!("(segment (start 20.000000 18.000000) (end 30.000000 18.000000) (width 0.250000) (layer \"F.Cu\") (net 1) (uuid \"{TRACK}\"))")));
    let scene = board::scene(&one).unwrap();
    assert_eq!(scene["tracks"][1]["layer"], "B.Cu");
    assert_eq!(scene["tracks"][0]["locked"], false);
    let via = scene["vias"][0]["id"].as_str().unwrap().to_owned();
    let moved = apply(
        &one,
        &CopperEdit {
            vias: vec![ViaEdit {
                id: Some(via.clone()),
                xy_nm: Some([31_000_000, 19_000_000]),
                size_nm: Some(800_000),
                ..Default::default()
            }],
            ..Default::default()
        },
    )
    .unwrap();
    let v = &board::scene(&moved).unwrap()["vias"][0];
    assert_eq!(
        (&v["xy"], &v["size"], &v["drill"]),
        (&json!([31.0, 19.0]), &json!(0.8), &json!(0.3))
    );
    let gone = |src: &str, ids: &[&str]| {
        let remove = ids.iter().map(|s| s.to_string()).collect();
        apply(
            src,
            &CopperEdit {
                remove,
                ..Default::default()
            },
        )
    };
    let bare = gone(&moved, &[&via, TRACK]).unwrap();
    let scene = board::scene(&bare).unwrap();
    assert!(scene["vias"].as_array().unwrap().is_empty());
    assert_eq!(scene["tracks"].as_array().unwrap().len(), 1);
    // Footprints, repeated, unknown, locked and grouped items are refused.
    assert!(gone(BOARD, &[ID]).is_err());
    assert!(gone(BOARD, &[TRACK, TRACK]).is_err());
    assert!(gone(BOARD, &["missing"]).is_err());
    let locked = BOARD.replace("(segment (start", "(segment (locked yes) (start");
    let grouped = BOARD.replace(
        " (segment (start",
        &format!(" (group \"\" (uuid \"g\") (members \"{TRACK}\"))\n (segment (start"),
    );
    for src in [&locked, &grouped] {
        assert_ne!(src, BOARD);
        assert!(
            gone(src, &[TRACK])
                .unwrap_err()
                .to_string()
                .contains("locked or grouped")
        );
        assert_eq!(board::scene(src).unwrap()["tracks"][0]["locked"], true);
    }
    let bad = |t: TrackEdit| {
        apply(
            BOARD,
            &CopperEdit {
                tracks: vec![t],
                ..Default::default()
            },
        )
        .is_err()
    };
    let id = || Some(TRACK.to_string());
    assert!(bad(TrackEdit {
        id: id(),
        ..Default::default()
    }));
    assert!(bad(TrackEdit {
        id: id(),
        layer: Some("B.Cu".into()),
        ..Default::default()
    }));
    assert!(bad(TrackEdit {
        id: id(),
        points: Some([[1, 1], [1, 1]]),
        ..Default::default()
    }));
    assert!(bad(TrackEdit {
        net: Some("SIGNAL".into()),
        ..Default::default()
    }));
}
