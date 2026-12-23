import sys
sys.path.insert(0,'.lab/python')
from kipy import KiCad
k=KiCad(timeout_ms=4000)
b=k.get_board()
print(k.get_version(),b.document)
from pathlib import Path
from kipy.geometry import Vector2
import tempfile, json
root=Path('.lab/editor').resolve()
assert Path(b.document.project.path).resolve()==root and b.name=='tinytapeout-demo.kicad_pcb'
original=(root/b.name).read_bytes()
out=Path(tempfile.mkdtemp(dir='.lab')).resolve()
def target():
    f,=[x for x in b.get_footprints() if x.id.value=='01085533-bb36-4c92-a765-6fd26d7dde65']
    return f
def move(x,drop):
    f=target()
    assert f.position.x==150500000 and f.position.y==60000000
    c=b.begin_commit()
    try:
        f.position=Vector2.from_xy(x,60000000)
        b.update_items([f])
    except Exception:
        b.drop_commit(c)
        raise
    if drop: b.drop_commit(c)
    else: b.push_commit(c,'Disposable C21 experiment')
def snapshot(name):
    p=out/name
    p.mkdir()
    b.save_as(str(p/b.name))
    assert (p/b.name).stat().st_size>0
snapshot('control')
move(155500000,True)
assert target().position.x==150500000
print('drop restored C21')
move(155500000,False)
assert target().position.x==155500000
snapshot('candidate')
assert (root/b.name).read_bytes()==original
print('push and copy verified',out)
b.revert()
print('reverted x',target().position.x)
