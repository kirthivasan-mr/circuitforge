"""Disposable failure probes. Run after check.py."""
import sys, tempfile, subprocess, json, shutil, os
from pathlib import Path
from hashlib import sha256
lab=Path('.lab').resolve()
tmp=Path(tempfile.mkdtemp(dir=lab))
src=lab/'source/tinytapeout-demo.kicad_pcb'
copy=tmp/src.name
shutil.copyfile(src,copy)
before=sha256(copy.read_bytes()).digest()
subprocess.run([sys.executable,'-c',"import sys,pathlib; pathlib.Path(sys.argv[1]).write_bytes(pathlib.Path(sys.argv[2]).read_bytes())",copy,lab/'moved.kicad_pcb'],check=True)
assert sha256(copy.read_bytes()).digest()!=before
print('stale disk snapshot detected')
part=tmp/'partial'
final=tmp/'published'
r=subprocess.run([sys.executable,'-c',"import os,sys; f=open(sys.argv[1],'xb'); f.write(b'(kicad_pcb'); f.flush(); os._exit(9)",part])
assert r.returncode==9 and part.exists() and not final.exists()
print('interrupted stage left only partial')
sys.path.insert(0,str(lab/'python'))
from kipy import KiCad
try:
    KiCad(socket_path='ipc://'+str(tmp/'missing.sock'),timeout_ms=500).get_version()
except Exception as e:
    print('absent backend',type(e).__name__,str(e)[:100])
else: raise AssertionError()
empty=tmp/'empty.kicad_pcb'
empty.write_text("""(kicad_pcb (version 20241229) (generator "pcbnew")
(layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
(gr_rect (start 10 10) (end 40 40) (stroke (width 0.05) (type default)) (fill none) (layer "Edge.Cuts"))
)""")
for case in ['empty','unknown']:
    if case=='unknown':
        empty.write_text(empty.read_text()[:-1]+' (cf_unknown 42))')
    report=tmp/(case+'.json')
    result=subprocess.run([sys.argv[1],'pcb','drc','--format','json','-o',report,empty],capture_output=True)
    print(case,result.returncode,report.exists(),result.stderr[:130])
    if report.exists():
        obj=json.loads(report.read_bytes())
        print(len(obj['violations']),len(obj['unconnected_items']))
