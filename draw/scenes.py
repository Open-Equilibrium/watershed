from pathlib import Path
import json
base=Path('draw')
for scene in ['quiet','marked','blink','motion','big','compact','controls','t1000','t10000','t20000','t50000','t100000','t200000']:
    d=base/scene
    d.mkdir(exist_ok=True)
    count=1400 if scene in ('big','compact') else 1
    css='''main{font:16px sans-serif;color:#142332;background:#fff;padding:12px;min-height:360px}
button,input{font:16px sans-serif;padding:6px;margin:4px}p{margin:0;height:22px}
i{display:block;width:12px;height:12px;background:#d33}
@keyframes blink{50%{opacity:0}}@keyframes motion{50%{transform:translateX(220px)}}'''
    if scene=='marked':css+='main{border-left:8px solid #bd1f94}'
    if scene=='compact':css=css.replace('height:22px','font-size:10px;height:12px')
    if scene=='blink':css+='i{animation:blink 1s infinite}'
    if scene=='motion':css+='i{animation:motion 1.4s linear infinite}'
    fields='<h2>Journey</h2><p>Select this sentence.</p><label>Name<input type="text" /></label><br /><label>Day<input type="date" /></label><br /><label>Departure<input type="time" /></label>'
    if scene.startswith('t'):
        fields='<div style={{height:'+str(int(scene[1:])-140)+'}} /><strong>LAST '+scene[1:]+'</strong>'
    if scene=='controls':
        fields='<label>Week<input type="week" defaultValue="2026-W15" /></label><input type="range" min="0" max="100" defaultValue="20" style={{writingMode:"vertical-lr",direction:"rtl",width:28,height:130}} />'
    (d/'app.ts').write_text('import { app } from "liquid:app";\nexport default app({ tables: {}, queries: {}, actions: {} });\n')
    (d/'scene.css').write_text(css+'\n')
    (d/'ui.tsx').write_text('''import { useState } from "liquid:app";
import "./scene.css";
export default function Scene() {
  const [turn, change] = useState(0);
  return <main><button onClick={() => change(turn+1)}>Change</button>
    {Array.from({length:COUNT}, (_,i) => <p key={i}>Row {i} after {turn} changes</p>)}
    <i />FIELDS</main>;
}
'''.replace('COUNT',str(count)).replace('FIELDS',fields))
