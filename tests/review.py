"""Run one review step on a private Probe copy. The caller chooses each action."""
from pathlib import Path
import json,sys,subprocess,shutil,os
win=sys.platform=='win32'
exe=Path('target/release/circuitforge.exe').resolve() if win else Path.home()/'cf-target/release/circuitforge'
root=(Path('.lab') if win else Path.home()/'cf-evidence')/('agent-'+sys.argv[1])
folder=root/'Probe'
if not folder.exists():
    shutil.copytree('samples/Probe',folder)
board=folder/'Probe.kicad_pcb'
def run(cmd,arguments,file=board):
    result=subprocess.run([exe,file,cmd,json.dumps(arguments)],capture_output=True,timeout=265)
    if result.returncode not in (0,3): raise Exception(result.stderr.decode()[-300:])
    return json.loads(result.stdout)
def show(data):
    print(json.dumps(data,indent=1))
    with (root/'record.jsonl').open('a',encoding='utf8') as log:
        print(json.dumps([sys.argv[2:],data]),file=log)
step=sys.argv[2]
if step=='inspect':
    r=run(step,{'query':'footprints'})
    show([r['revision'],[[p['ref'],p['id'],p['xy_nm'],p['pads'][0]['net']] for p in r['items']]])
elif step=='preview':
    revision,uid,x,y=sys.argv[3:]
    r=run(step,dict(revision=revision,id=uid,x_nm=int(x),y_nm=int(y)))
    evidence=run('validate',dict(transaction=r['transaction']))['preview']
    v=evidence['validation']
    assert evidence['digest']==r['digest'] and evidence['validation']==r['validation']
    show([r['transaction'],r['digest'],v['kicad'],v['allowed'],v['baseline_errors'],[x['type'] for x in v['new_or_uncertain']],v['candidate_warnings_or_exclusions']])
elif step=='commit':
    tx,digest=sys.argv[3:]
    exported=Path(run('transaction',dict(action='commit',transaction=tx,digest=digest))['output'])/board.name
    assert board.read_bytes()==Path('samples/Probe/Probe.kicad_pcb').read_bytes()
    cli=os.getenv('CIRCUITFORGE_KICAD') or (Path(os.environ['LOCALAPPDATA'])/'Programs/KiCad/10.0/bin/kicad-cli.exe' if win else 'kicad-cli')
    if win: exported=root.resolve()/exported.parent.name/exported.name
    report=root/'reopen.json'
    subprocess.run([cli,'pcb','drc','--format','json','--severity-all','--refill-zones','--all-track-errors','-o','../reopen.json',exported.name],cwd=exported.parent,check=True,stdout=subprocess.DEVNULL,timeout=120)
    findings=json.loads(report.read_bytes())
    assert not findings['violations'] and not findings['unconnected_items']
    assert board.read_bytes().replace(b'(at 20 28)',b'(at 30.000000 28)')==exported.read_bytes()
    show([exported.parent.name,run('inspect',dict(query='footprints',filter='TP3'),exported)['items'][0]['xy_nm'],'source unchanged, one X coordinate edited, independent KiCad DRC clean'])
elif step=='abort':
    show(run('transaction',dict(action='abort',transaction=sys.argv[3])))
