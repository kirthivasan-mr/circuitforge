"""Live CLI integration, isolated saved-project conflict and recovery."""
from pathlib import Path
import json,sys,subprocess,shutil,tempfile
exe=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/circuitforge'+('.exe' if sys.platform=='win32' else '')).resolve()
root=Path(tempfile.mkdtemp(dir='.lab')).resolve()
print("Test root",root,flush=True)
src=shutil.copytree('samples/Probe',root/'Probe')
board=src/'Probe.kicad_pcb'
def run(cmd,expect=0,**args):
    r=subprocess.run([exe,board,cmd,json.dumps(args)],capture_output=True,text=True,timeout=270)
    assert r.returncode==expect,(r.stdout,r.stderr)
    return json.loads(r.stdout if expect==0 else r.stderr)
data=run('inspect',query='footprints',filter='TP3')
item,=data['items']
preview=run('preview',id=item['id'],revision=data['revision'],x_nm=30000000,y_nm=28000000)
assert preview['validation']['allowed'] and not preview['validation']['candidate_warnings_or_exclusions']
tx=preview['transaction']
state=root/'.circuitforge'/tx
args=dict(transaction=tx,digest=preview['digest'],action='commit')
rules=src/'Probe.kicad_dru'
saved=rules.read_bytes()
subprocess.run([sys.executable,'-c',"import sys;open(sys.argv[1],'ab').write(b'\\n')",rules],check=True)
assert 'files changed' in run('transaction',2,**args)['error']
rules.write_bytes(saved)
candidate=state/'candidate'/board.name
good=candidate.read_bytes()
candidate.write_bytes(good+b' ')
assert 'changed' in run('transaction',2,**args)['error']
candidate.write_bytes(good)
assert not list(root.glob('*.cf-export-*'))
collision=root/('Probe.cf-export-'+tx[:16])
collision.mkdir()
(collision/'keep').write_text('existing')
assert 'in the way' in run('transaction',2,**args)['error']
assert (collision/'keep').read_text()=='existing'
collision.rename(root/'unrelated')
out=Path(run('transaction',**args)['output'])
assert (out/board.name).read_bytes()==good
# Recreate the exact filesystem state after rename and before receipt.
(state/'commit').unlink()
assert run('transaction',**args)['replayed']
assert (state/'commit').exists()
args['action']='undo'
undo=Path(run('transaction',**args)['output'])
for f in src.rglob('*'):
    if f.is_file() and f.suffix!='.kicad_prl':
        assert (undo/f.relative_to(src)).read_bytes()==f.read_bytes()
        if f!=board: assert (out/f.relative_to(src)).read_bytes()==f.read_bytes()
print('PASS: CLI preview, competing writer, candidate tamper, export, recovered receipt, undo')
