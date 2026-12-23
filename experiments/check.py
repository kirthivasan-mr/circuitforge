"""From repository root, after compiling move.rs and fetching the reference files."""
from pathlib import Path
from hashlib import sha256
import json, subprocess, shutil, tempfile, time, sys, collections
lab = Path('.lab').resolve()
sys.path.insert(0, str(lab/'python'))
import sexpdata as sx
cli = sys.argv[1]
root = Path(tempfile.mkdtemp(dir=lab))
name = 'tinytapeout-demo.kicad_pcb'
src = lab/'source'/name
digest = lambda p: sha256(p.read_bytes()).hexdigest()
assert digest(src) == '0d26bf9b6d561e32cf610d428541d6433e60b45e1838f34f73467e25b9144814'
log = dict(version=subprocess.check_output([cli,'version'],text=True).strip(), runs={})
for case in ['base','moved','repeat','cancel','broken']:
    folder = shutil.copytree(lab/'source', root/case)
    path = folder/name
    if case in ['moved','repeat','cancel']:
        path.unlink()
        subprocess.run([lab/'move.exe',src,path],check=True)
        if case == 'cancel':
            shutil.copyfile(src,path)
    if case == 'broken':
        path.write_bytes(b'(kicad_pcb (version')
    before = digest(path)
    out = folder/'drc.json'
    t=time.perf_counter()
    r=subprocess.run([cli,'pcb','drc','--refill-zones','--all-track-errors','--format','json','--severity-all','-o',out,path],capture_output=True,text=True,timeout=120)
    row=log['runs'][case]=dict(board=before,seconds=round(time.perf_counter()-t,3),exit=r.returncode)
    assert before==digest(path)
    if case=='broken':
        assert r.returncode or not out.exists()
        row['report']=out.exists()
        continue
    assert r.returncode==0, r.stderr
    data=json.loads(out.read_bytes())
    errors=[]
    for category in ['violations','unconnected_items','schematic_parity']:
        for v in data.get(category,[]):
            if v['severity']=='error':
                errors.append((category,v['type'],tuple(sorted(i['uuid'] for i in v['items']))))
    row['counts']=dict(collections.Counter(x[1] for x in errors))
    current=collections.Counter(errors)
    if case=='base': baseline=current
    if case=='moved': test=current
    if case in ['repeat','cancel']:
        prior=test if case=='repeat' else baseline
        assert before==(log['runs']['moved']['board'] if case=='repeat' else digest(src))
        row['same_bytes_different_keys']=list((prior-current).elements())+list((current-prior).elements())
    row['connections']=data.get('unconnected_items',[])
    row['added']=list((current-baseline).elements())
    row['removed']=list((baseline-current).elements())
    print(case,row['counts'],len(row['added']),flush=True)
board=sx.loads(src.read_text(encoding='utf8'))
children=lambda x,k:[y for y in x if isinstance(y,list) and str(y[0])==k]
fps=children(board,'footprint')
fp,=[f for f in fps if children(f,'uuid')[0][1]=='01085533-bb36-4c92-a765-6fd26d7dde65']
log['inspection']=dict(footprints=len(fps),pads=[str(children(p,'net')) for p in children(fp,'pad')],pose=children(fp,'at')[0][1:])
assert log['runs']['moved']['added']
Path('experiments/results.json').write_text(json.dumps(log,indent=2)+'\n')
print(root,log['inspection'])
