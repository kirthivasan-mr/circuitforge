//! Stopping the autorouter. It is one switch for the whole program, so this test
//! has a program of its own.
use circuitforge_core::board::router::{self, Constraints, Watch};
use serde_json::Value;
use std::time::{Duration, Instant};

/// Many nets in reverse order on one layer: no complete answer, so the search
/// uses its time.
fn tangle() -> String {
    let n = 24;
    let (mut nets, mut pads) = (String::new(), String::new());
    for i in 1..=n {
        nets += &format!(r#"(net {i} "N{i}")"#);
        for (name, x, y) in [("a", 4, 2 * i), ("b", 56, 2 * (n + 1 - i))] {
            pads += &format!(
                r#"(pad "{name}{i}" smd rect(at {x} {y})(size 1 1)(layers "F.Cu")(net {i} "N{i}"))"#
            );
        }
    }
    format!(
        r#"(kicad_pcb (version 20241229)(layers (0 "F.Cu" signal)(2 "B.Cu" signal))
        (gr_rect(start 0 0)(end 60 52)(layer "Edge.Cuts")){nets}
        (footprint "A"(layer "F.Cu")(at 0 0){pads})
        (zone (layers "B.Cu")(keepout(tracks not_allowed)(vias not_allowed))(polygon(pts(xy 0 0)(xy 60 0)(xy 60 52)(xy 0 52)))))"#
    )
}

#[test]
fn a_stopped_search_ends_soon_and_shows_its_progress() {
    let limit = Duration::from_secs(60);
    let run = || {
        let _watch = Watch::start(limit);
        router::reroute(
            &tangle(),
            &Value::Null,
            None,
            100,
            limit,
            &Constraints::default(),
        )
    };
    assert!(router::progress().is_none());
    std::thread::scope(|s| {
        let job = s.spawn(run);
        let begin = Instant::now();
        let seen = loop {
            assert!(begin.elapsed() < Duration::from_secs(30), "no progress");
            assert!(!job.is_finished(), "ended before the stop");
            match router::progress() {
                Some(p) if p.total > 0 => break p,
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        assert!(
            seen.total == 24 && seen.open <= 24,
            "{} {}",
            seen.open,
            seen.total
        );
        let asked = Instant::now();
        router::stop(true);
        let _ = job.join().unwrap();
        assert!(
            asked.elapsed() < Duration::from_secs(3),
            "{:?}",
            asked.elapsed()
        );
    });
    assert!(router::progress().is_none());
    // The next run is not stopped.
    router::stop(false);
    let two = router::reroute(
        &tangle(),
        &Value::Null,
        None,
        1,
        Duration::from_secs(4),
        &Constraints::default(),
    );
    assert!(two.is_ok());
}
