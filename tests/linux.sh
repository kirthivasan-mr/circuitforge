#!/bin/bash
set -eu
export PATH="$HOME/.cargo/bin:$PATH"
build=$(mktemp -d)
mkdir -p "$build/samples" "$build/.lab"
cp -r Cargo.toml Cargo.lock build.rs rust-toolchain.toml src core ui tests vendor assets "$build"
cp -r samples/Blank samples/Probe samples/TinyTapeout "$build/samples/"
export CARGO_TARGET_DIR="$HOME/cf-target"
cd "$build"
ln -s "$CARGO_TARGET_DIR" target
kicad-cli version
cargo test --workspace --release --locked -q
cargo build --release --locked -q
python3 tests/export.py
python3 tests/mcp.py
python3 - <<'PY'
import subprocess,json
for q in ['connectivity','erc']:
    result=json.loads(subprocess.check_output(['target/release/circuitforge','samples/TinyTapeout/tinytapeout-demo.kicad_pcb','inspect',json.dumps({'query':q,'filter':'C21'})]))
    assert result['total']>0
    if q=='connectivity': assert len(result['sheets'])==2
    print(q,result['total'])
PY
echo "Linux checks passed" 
