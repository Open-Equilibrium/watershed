from pathlib import Path
from pixels import watch
import ctypes as c
import tempfile, json, os, socket, subprocess as sp, sys, time
platform, ways = sys.argv[1:]
out = Path('observations')
phone = platform == 'android'
windows = platform == 'windows'
suffix = '.exe' if windows else ''
lab = Path('target/release/examples/app_lab'+suffix).resolve()
worker = Path('target/release/liquid-app-worker'+suffix).resolve()
env = dict(os.environ, APP_LAB=str(lab), APP_WORKER=str(worker), TRIAL_GUESS='400', TRIAL_RULES='1', TRIAL_SPARES='0', TRIAL_EAGER='2', TRIAL_TICKS='1')
pause = time.sleep
clock = time.perf_counter
def log(**fields):
    row = dict(platform=platform, way=way, scene=scene, **fields)
    if windows:
        row['warning']='worker not confined'
        row['webView2']=runtime
    with (out/'results.jsonl').open('a', encoding='utf8') as f:
        print(json.dumps(row), file=f)
    print(way,scene,list(fields),fields.get('error',''))
def ask(op,**args):
    file.write((json.dumps(dict(do=op,**args))+'\n').encode())
    raw=file.readline()
    if not raw: raise RuntimeError('Liquid closed before '+op)
    reply=json.loads(raw)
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
    elif windows:
        pt=(c.c_long*2)(round(x),round(y))
        user=c.windll.user32
        if not user.ClientToScreen(c.c_void_p(int(wid)),pt):raise RuntimeError('No window')
        user.SetCursorPos(*pt)
        user.mouse_event(2,0,0,0,0)
        user.mouse_event(4,0,0,0,0)
    else: sp.run(['xdotool','mousemove','--window',wid,str(round(x)),str(round(y)),'click','1'],check=True)
def process_sample(root):
    pending=[root]
    rows={}
    while pending:
        pid=pending.pop()
        if pid in rows: continue
        try:
            proc=Path('/proc')/str(pid)
            s=(proc/'stat').read_text().split(') ')[1].split()
            for children in proc.glob('task/*/children'):pending.extend(map(int,children.read_text().split()))
            pss=next(int(line.split()[1]) for line in (proc/'smaps_rollup').read_text().splitlines() if line.startswith('Pss:'))
            rows[pid]=[(proc/'comm').read_text().strip(),pss,int(s[11])+int(s[12])]
        except (OSError,StopIteration):continue
    return rows
def device_sample():
    import re
    rows={}
    for line in adb('shell','ps','-A','-o','PID,TIME,NAME').decode().splitlines():
        if not any(k in line for k in ('com.example.drawtrial','webview:sandboxed','webview:privileged')):continue
        pid,elapsed,name=line.split(None,2)
        stats=adb('shell','dumpsys','meminfo',pid).decode()
        size=re.search(r'TOTAL PSS:\s*(\d+)',stats)
        ticks=0
        for part in elapsed.split(':'):ticks=ticks*60+int(float(part))
        rows[pid]=[name,int(size[1]) if size else None,ticks]
    return rows
def usage():
    wait=60 if scene in ('empty','quiet','ten') else 5
    if windows:
        def sample():return json.loads(sp.check_output(['pwsh','-NoProfile','-File','draw/window.ps1',str(child.pid),'usage']))
        first=sample()
        then=clock()
        pause(wait)
        last=sample()
        log(first=first,last=last,seconds=clock()-then)
    else:
        root=int(os.environ['APP_HOST_PID']) if phone else child.pid
        device=device_sample() if phone else None
        a=clock()
        before=process_sample(root)
        pause(wait)
        after=process_sample(root)
        seconds=clock()-a
        log(seconds=seconds,ticks=os.sysconf('SC_CLK_TCK'),before=before,after=after,pssKiB=sum(r[1] for r in after.values()),deviceBefore=device,deviceAfter=device_sample() if phone else None)
def reappeared(old=None):
    until=clock()+20
    while True:
        state=ask('state')
        if state['live'][0] and state['ids']!=old or clock()>=until:
            pause(.5)
            return ask('state')
        pause(.25)

def openings():
    global runtime
    def background():
        if not windows:return None
        command='@(Get-Process -Name MsMpEng,smartscreen -ErrorAction SilentlyContinue | Select-Object Name,CPU) | ConvertTo-Json -Compress'
        return sp.run(['pwsh','-NoProfile','-Command',command],capture_output=True,text=True,timeout=12).stdout.strip()
    prepared=None
    for part in ('first','second','afterClose','prepared'):
        if part in ('afterClose','prepared'):
            ask('close')
            pause(.4)
        if part=='prepared':
            start=clock()
            prepared=ask('prepare')
            log(preparationMs=(clock()-start)*1000,preparedId=prepared,history=ask('history'))
        def opening():
            return ask('open',apps=['quiet'],sealed=way=='B',wide=390 if phone else 760,more=part=='second')
        rect=(20,428,740,696) if phone else (150,180,520,355) if windows else (275,180,520,355)
        before=background()
        opened,samples=watch(platform,wid,rect,opening,1.3)
        state=ask('state')
        runtime=state.get('runtime')
        log(part=part,backgroundBefore=before,backgroundAfter=background(),openingMs=opened,history=ask('history'),pixels=samples,ids=state['ids'])
        shot(part)
        if way=='B' and part=='prepared':
            assert prepared is not None and state['ids']==[prepared], 'Prepared view was discarded'
        if part=='first':
            x,y,*_=state['boxes'][0]
            click(x+42,y+30)
            pause(.75)

def measure():
    if scene=='opening':return openings()
    count={'empty':0,'ten':10,'trace':10,'three':3}.get(scene,1)
    start=clock()
    opening=lambda:ask('open',apps=['marked' if scene=='trace' else 'quiet' if count>1 else scene]*count,sealed=way=='B',wide=390 if phone else 760)
    watched=scene in ('quiet','ten')
    opened,samples=watch(platform,wid,(20,428,740,696) if phone else (270,175,470,380),opening,.8) if watched else (opening(),None)
    log(callbackMs=opened,openPixels=samples)
    pause(1)
    global runtime
    state=ask('state')
    runtime=state.get('runtime')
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
            _,samples=watch(platform,wid,(round(x*2)+20,round(y*2)+110,500,40 if scene=='quiet' else 400) if phone else (round(x)+12,round(y)+60,250,18 if scene=='quiet' else 200),lambda:click(x+42,y+30),1.2)
            if phone:pause(1)
            shot('change'+str(i))
            log(click=i+1,clickPixels=samples,sent=ask('state')['sent'])
    if scene=='quiet':
        log(semantics=ask('semantics'))
        if phone:
            import xml.etree.ElementTree as xml
            try:document=adb('exec-out','uiautomator','dump','/dev/tty').decode()
            except (sp.SubprocessError,UnicodeDecodeError):document=''
            if '</hierarchy>' in document:
                tree=xml.fromstring(document[:document.index('</hierarchy>')+12])
                log(access=[{k:n.get(k) for k in ('class','text','content-desc','checked','enabled','focusable')} for n in tree.iter('node') if n.get('package')=='com.example.drawtrial'])
            click(x+138,y+210)
            adb('shell','input','text','Cafe')
            pause(.5)
            shot('typed')
            adb('shell','input','keyevent','KEYCODE_TAB')
            adb('shell','input','text','05142026')
            pause(.5)
            shot('dates')
            check=ask('state')
            log(inputCheck={key:check[key] for key in ('focus','pageUnchanged','fieldKind')})
            assert check['pageUnchanged'], 'Input escaped to the surrounding Page'
            adb('shell','input','keyevent','KEYCODE_ESCAPE')
        else:
            if platform=='linux':
                def keys(*args):sp.run(['xdotool',*args],check=True)
                keys('windowfocus',wid)
            else:
                def keys(*args):
                    sp.run(['pwsh','-NoProfile','-File','draw/keys.ps1',*args],check=True)
            click(x+138,y+210)
            keys('type','--delay','80','Café')
            pause(.4)
            shot('typed')
            keys('key','ctrl+a','ctrl+c','Right','ctrl+v')
            pause(.3)
            shot('paste')
            keys('key','ctrl+z')
            pause(.5)
            shot('undo')
            keys('key','Tab','0','5','Tab','1','4','Tab','2','0','2','6','Tab','1','0','Tab','2','4')
            pause(.5)
            shot('dates')
        ask('focus',at='outside' if phone else 'before')
        pause(.4)
        ask('scroll',to=ask('state')['most'])
        pause(2)
        away=ask('state')
        log(away=away)
        ask('scroll',to=0)
        pause(2)
        back=reappeared() if way=='B' else ask('state')
        log(back=back,cycled=not away['live'][0] and back['live'][0] and back['ids']!=state['ids'] if way=='B' else None)
        shot('back')
        if way=='B':
            ask('endRenderer')
            pause(2)
            log(recovered=reappeared(back['ids']))
            shot('recovered')
        if not phone:
            ask('width',to=390)
            pause(.7)
            shot('narrow')
            ask('width',to=760)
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
    if scene=='trace':
        rect=(round(x)-12,80,480,500)
        for to,speed in [(3800,600),(0,2400),(3800,2400),(0,600)]:
            _,samples=watch(platform,wid,rect,lambda:ask('scroll',to=to,ms=round(3800000/speed)),.4,markers=True)
            log(speed=speed,to=to,trace=samples)
        shot('back')
    if scene=='ten':
        for to,speed in [(3800,600),(0,2400),(3800,2400),(0,600)]:
            start=clock()
            _,samples=watch(platform,wid,(20,160,740,940) if phone else (270,80,470,470),lambda:ask('scroll',to=to,ms=round(3800000/speed)),.25)
            log(speed=speed,to=to,scrollPixels=samples)
            pause(.5)
            shot(f'{speed}-{to}')
def census():
    if windows:raise ValueError("Synthetic Windows fixtures only")
    opened=ask('open',apps=[scene],sealed=way=='B',wide=390 if phone else 760)
    pause(.25)
    state=ask('state')
    x,y,w,h=map(round,state['boxes'][0])
    log(height=h,width=w,live=state['live'],known=state['known'])
    if way=='B' and (not state['tall'].get(scene) or not state['live'][0]):
        raise ValueError('Missing live picture')
    for index,offset in enumerate(range(0,h,600)):
        ask('scroll',to=y-60+offset)
        pause(.15 if h>2048 else .08)
        if phone:shot(index)
        else:
            filename=out/(scene+('.'+str(index) if index else '')+'.png')
            sp.run(['import','-window',wid,'-crop',f'{w}x{min(h-offset,600)}+{x}+60','+repage','-strip',str(filename)],check=True,timeout=10)
    log(captured=index+1)

with socket.socket() as listener:
    listener.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1)
    listener.bind(('127.0.0.1',43454))
    listener.listen(1)
    listener.settimeout(45)
    for way in ways:
        scene='startup'
        runtime=None
        if windows:env['PAGE_CACHE']=tempfile.mkdtemp(prefix='liquid-trial-')
        if phone:
            adb('shell','am','force-stop','com.example.drawtrial')
            adb('shell','am','start','-W','-n','com.example.drawtrial/.MainActivity')
        else:
            child=sp.Popen(['display/drawtrial.exe' if windows else '/opt/liquid/liquid'],env=env)
            log(installedBytes=sum(p.stat().st_size for p in Path('display').rglob('*') if p.is_file())+lab.stat().st_size+worker.stat().st_size)
        with listener.accept()[0] as pipe, pipe.makefile('rwb',buffering=0) as file:
            pipe.settimeout(55)
            assert file.readline().strip()==b'ready'
            pause(1)
            if platform=='linux':wid=sp.check_output(['xdotool','search','--onlyvisible','--name','^Liquid$']).splitlines()[-1].decode()
            if windows:wid=sp.check_output(['pwsh','-NoProfile','-Command',f'(Get-Process -Id {child.pid}).MainWindowHandle']).decode().strip()
            if phone:wid=None
            errors=0
            survey=Path('draw/public').is_dir()
            subset=out/'affected.txt'
            if survey:cases=[row.split()[0] for row in subset.read_text().splitlines()] if subset.exists() else sorted(p.name for p in Path('draw/public').iterdir())
            for scene in cases if survey else ['quiet'] if os.getenv('ONLY_FOCUS') else ['opening'] if os.getenv('ONLY_OPENINGS') else ['empty','opening','quiet','three','ten','big','compact','blink','motion','controls','t1000','t10000','t20000','t50000','t100000','t200000',*([] if phone else ['trace'])]:
                try: census() if survey else measure()
                except ValueError as e:
                    errors+=1
                    log(error=str(e))
                    if errors>=(12 if survey else 3): raise
                finally: ask('close')
                if not survey:pause(.5)
        if phone: adb('shell','am','force-stop','com.example.drawtrial')
        else:child.wait(timeout=10)
        log(done=True,errors=errors)
    if phone and 'B' in ways:
        scene='afterRestart'
        adb('shell','am','start','-W','-n','com.example.drawtrial/.MainActivity')
        with listener.accept()[0] as pipe, pipe.makefile('rwb',buffering=0) as file:
            pipe.settimeout(55)
            assert file.readline().strip()==b'ready'
            counts=ask('profiles')
            log(profileCleanup=counts)
            assert counts['remaining']==0
        adb('shell','am','force-stop','com.example.drawtrial')
