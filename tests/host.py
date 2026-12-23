"""Send local tool requests through the installed Codex app-server. No model invocation."""
from pathlib import Path
import json, subprocess, sys, shutil, tempfile, threading
exe=Path(sys.argv[1] if len(sys.argv)>1 else 'target/release/circuitforge.exe').resolve()
root=Path(tempfile.mkdtemp(dir='.lab')).resolve()
board=shutil.copytree('samples/Probe',root/'Probe')/'Probe.kicad_pcb'
args=['codex','app-server','--stdio','-c','mcp_servers.cf_local.command='+json.dumps(str(exe)),'-c','mcp_servers.cf_local.args='+json.dumps([str(board),'mcp']),'-c','mcp_servers.cf_local.tool_timeout_sec=260']
p=subprocess.Popen(args,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding='utf8')
timer=threading.Timer(300,p.kill)
timer.start()
def rpc(method,**params):
    print(json.dumps(dict(method=method,id=123,params=params)),file=p.stdin,flush=True)
    for line in p.stdout:
        msg=json.loads(line)
        if msg.get('id')==123:
            if 'error' in msg: raise RuntimeError(str(msg['error'])[:300])
            return msg['result']
    raise RuntimeError('host exited')
def tool(name,**kw):
    result=rpc('mcpServer/tool/call',threadId=thread,server='cf_local',tool='cf_'+name,arguments=kw)
    data=result.get('structuredContent') or json.loads(result['content'][0]['text'])
    print(name,str(data)[:260],flush=True)
    return data
try:
    rpc('initialize',clientInfo={'name':'cf_test','version':'1'},capabilities={'experimentalApi':True})
    print('{"method":"initialized"}',file=p.stdin,flush=True)
    thread=rpc('thread/start',ephemeral=True,cwd=str(Path.cwd()))['thread']['id']
    status=rpc('mcpServerStatus/list',threadId=thread,serverName='cf_local')
    assert 'cf_preview' in str(status),str(status)[:200]
    data=tool('inspect',query='footprints',filter='TP3')
    fp,=data['items']
    move=tool('preview',revision=data['revision'],id=fp['id'],x_nm=30000000,y_nm=28000000)
    tx=move['transaction']
    assert tool('validate',transaction=tx)['preview']['validation']['allowed']
    out=Path(tool('transaction',action='commit',transaction=tx,digest=move['digest'])['output'])
    result=json.loads(subprocess.check_output([exe,out/board.name,'inspect','{"query":"footprints","filter":"TP3"}']))
    assert result['items'][0]['xy_nm']==[30000000,28000000]
    print('PASS Codex host export reopened')
finally:
    timer.cancel()
    p.stdin.close()
    try:p.wait(5)
    except subprocess.TimeoutExpired:p.kill()
