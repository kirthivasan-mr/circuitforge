// One byte-preserving experiment for the pinned Tiny Tapeout demo only.
use std::{env, fs, io::Write, time::Instant};
fn main() {
    let args: Vec<_> = env::args().collect();
    let source = fs::read(&args[1]).unwrap();
    let t = Instant::now();
    let marker = b"(uuid \"01085533-bb36-4c92-a765-6fd26d7dde65\")\n\t\t(at 150.5 60 180)";
    let mut matches = source.windows(marker.len()).enumerate()
        .filter(|(_, w)| *w == marker);
    let start = matches.next().expect("wrong fixture").0;
    assert!(matches.next().is_none());
    let mut moved = source.clone();
    let end = start + marker.len();
    let pose = b"(at 155.5 60 180)";
    moved[end-pose.len()..end].copy_from_slice(pose);
    println!("C21 x +5 mm, {} bytes, scan+copy {:?}", moved.len(), t.elapsed());
    let mut out = fs::File::create_new(&args[2]).unwrap();
    out.write_all(&moved).unwrap();
    out.sync_all().unwrap();
    assert_eq!(fs::read(&args[2]).unwrap(), moved);
    assert_eq!(fs::read(&args[1]).unwrap(), source);
}
