from pathlib import Path
import json, os, socket, subprocess as sp, sys, time
platform, ways = sys.argv[1:]
out = Path('observations')
phone = platform == 'android'
windows = platform == 'windows'
suffix = '.exe' if windows else ''
lab = Path('target/debug/examples/app_lab'+suffix).resolve()
worker = Path('target/debug/liquid-app-worker'+suffix).resolve()
env = dict(os.environ, APP_LAB=str(lab), APP_WORKER=str(worker), TRIAL_GUESS='400', TRIAL_RULES='1', TRIAL_SPARES='0', TRIAL_EAGER='2', TRIAL_TICKS='1')
pause = time.sleep
clock = time.perf_counter
def log(**fields):
    row = dict(platform=platform, way=way, scene=scene, **fields)
    if windows: row['warning']='worker not confined'
    with (out/'results.jsonl').open('a', encoding='utf8') as f:
        print(json.dumps(row), file=f)
    print(way,scene,list(fields),fields.get('error',''))
def ask(op,**args):
    file.write((json.dumps(dict(do=op,**args))+'\n').encode())
    reply=json.loads(file.readline())
    if 'error' in reply: raise ValueError(reply['error'])
    return reply['answer']
def adb(*args):
    return sp.check_output(['adb',*map(str,args)],timeout=25)
def shot(name):
    p=out/f'{way}-{scene}-{name}.png'
    if phone: p.write_bytes(adb('exec-out','screencap','-p'))
    elif windows:
        sp.run(['pwsh','-NoProfile','-File','draw/window.ps1',str(child.pid),str(p.resolve())],check=True)
    else: sp.run(['import','-window',wid,str(p)],check=True,timeout=10)
def click(x,y):
    if phone: adb('shell','input','tap',int(2*x),int(2*y))
    elif windows: sp.run(['pwsh','-NoProfile','-File','draw/window.ps1',str(child.pid),'click',str(round(x)),str(round(y))],check=True)
    else: sp.run(['xdotool','mousemove','--window',wid,str(round(x)),str(round(y)),'click','1'],check=True)
def usage():
    if phone:
        log(memory=adb('shell','dumpsys','meminfo','com.example.drawtrial').decode())
    elif windows:
        log(family=sp.check_output(['pwsh','-NoProfile','-File','draw/window.ps1',str(child.pid),'usage']).decode())
    else:
        def snapshot():
            pending=[child.pid]
            rows={}
            while pending:
                pid=pending.pop()
                if pid in rows: continue
                try:
                    proc=Path('/proc')/str(pid)
                    s=(proc/'stat').read_text().split(') ')[1].split()
                    pss=next(int(line.split()[1]) for line in (proc/'smaps_rollup').read_text().splitlines() if line.startswith('Pss:'))
                    rows[pid]=[(proc/'comm').read_text().strip(),pss,int(s[11])+int(s[12])]
                    for children in proc.glob('task/*/children'):pending.extend(map(int,children.read_text().split()))
                except (OSError,StopIteration):continue
            return rows
        a=clock()
        before=snapshot()
        pause(5)
        after=snapshot()
        log(seconds=clock()-a,ticks=os.sysconf('SC_CLK_TCK'),before=before,after=after,pssKiB=sum(r[1] for r in after.values()))
def measure():
    count={'empty':0,'ten':10,'three':3}.get(scene,1)
    start=clock()
    opened=ask('open',apps=['quiet' if count>1 else scene]*count,sealed=way=='B',wide=390 if phone else 760)
    log(callbackMs=opened,allMs=(clock()-start)*1000)
    pause(1)
    state=ask('state')
    log(state=state)
    shot('start')
    if scene in ('empty','quiet','three','ten','blink','motion'):usage()
    if not count:return
    x,y,w,h=state['boxes'][0]
    if h<90:raise ValueError('App did not expand')
    if scene in ('blink','motion'):
        ask('scroll',to=state['most'])
        pause(1)
        log(hidden=ask('state')['boxes'])
        usage()
    if scene in ('quiet','big','compact'):
        for i in range(3):
            start=clock()
            click(x+42,y+30)
            pause(.6)
            shot('change'+str(i))
            log(click=i+1,captureMs=(clock()-start)*1000,sent=ask('state')['sent'])
    if scene=='quiet':
        log(semantics=ask('semantics'))
        ask('dark',on=True)
        ask('size',to=2)
        pause(.7)
        shot('dark-large')
        ask('size',to=1)
        ask('dark',on=False)
    if scene in ('big','compact') or scene.startswith('t') and scene not in ('ten','three'):
        ask('scroll',to=max(0,y+h-650))
        pause(1)
        shot('last')
        log(bottom=ask('state')['boxes'])
    if scene=='ten':
        for to,speed in [(3800,600),(0,2400),(3800,2400),(0,600)]:
            start=clock()
            ask('scroll',to=to,ms=round(3800000/speed))
            log(speed=speed,to=to,seconds=clock()-start)
            pause(.5)
            shot(f'{speed}-{to}')
with socket.socket() as listener:
    listener.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1)
    listener.bind(('127.0.0.1',43454))
    listener.listen(1)
    listener.settimeout(45)
    for way in ways:
        scene='startup'
        if phone: adb('shell','am','start','-n','com.example.drawtrial/.MainActivity')
        else:
            child=sp.Popen(['display/drawtrial.exe' if windows else '/opt/liquid/liquid'],env=env)
            log(installedBytes=sum(p.stat().st_size for p in Path('display').rglob('*') if p.is_file())+lab.stat().st_size+worker.stat().st_size)
        with listener.accept()[0] as pipe, pipe.makefile('rwb',buffering=0) as file:
            pipe.settimeout(55)
            assert file.readline().strip()==b'ready'
            pause(1)
            if platform=='linux':wid=sp.check_output(['xdotool','search','--onlyvisible','--name','^Liquid$']).splitlines()[-1].decode()
            errors=0
            for scene in ['empty','quiet','three','ten','big','compact','blink','motion','controls','t1000','t10000','t20000','t50000','t100000','t200000']:
                try: measure()
                except ValueError as e:
                    errors+=1
                    log(error=str(e))
                    if errors>=3: raise
                finally: ask('close')
                pause(.5)
        if phone: adb('shell','am','force-stop','com.example.drawtrial')
        else:child.wait(timeout=10)
        log(done=True,errors=errors)
