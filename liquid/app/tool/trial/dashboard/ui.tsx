import { useAction, useMemo, useQuery, useState } from "liquid:app";
import "./board.css";

type Berth = { id: string; berth: string; vessel: string; cargo: string; moves: number; planned: number; eta: string; held: boolean };
type Flow = { hour: number; inbound: number; outbound: number };

const KINDS = ["Dry", "Reefer", "Mixed", "Bulk", "Tanker"];
const percent = (berth: Berth) => Math.round((berth.moves / berth.planned) * 100);
const noise = (index: number) => Math.abs(Math.sin(index * 12.9898) * 43758.5453) % 1;

function Stat({ label, value, unit, trend, note }: { label: string; value: string; unit?: string; trend: number[]; note: string }) {
  const most = Math.max(...trend);
  const points = trend.map((v, i) => `${(i / (trend.length - 1)) * 100},${24 - (v / most) * 22}`).join(" ");
  return <div className="stat">
    <h3>{label}</h3>
    <div className="value">{value}{unit && <small>{unit}</small>}</div>
    <svg viewBox="0 0 100 24" preserveAspectRatio="none" aria-hidden><polyline points={points} /></svg>
    <p>{note}</p>
  </div>;
}

function Lines({ flow }: { flow: Flow[] }) {
  const [at, setAt] = useState<number | null>(null);
  const most = Math.ceil(Math.max(...flow.flatMap((f) => [f.inbound, f.outbound])) / 50) * 50;
  const x = (hour: number) => 34 + (hour / 23) * 450;
  const y = (value: number) => 190 - (value / most) * 176;
  const line = (of: "inbound" | "outbound") => flow.map((f, i) => `${i ? "L" : "M"}${x(f.hour).toFixed(1)} ${y(f[of]).toFixed(1)}`).join("");
  return <svg className="chart" viewBox="0 0 496 214" role="img" aria-label="Container moves for each hour, inbound and outbound">
    <defs><linearGradient id="wash" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor="var(--hot)" stopOpacity="0.45" /><stop offset="1" stopColor="var(--hot)" stopOpacity="0" /></linearGradient></defs>
    {[0, 1, 2, 3].map((step) => <g key={step}><line className="grid" x1="34" x2="484" y1={y((most / 3) * step)} y2={y((most / 3) * step)} /><text x="28" y={y((most / 3) * step) + 4} textAnchor="end">{Math.round((most / 3) * step)}</text></g>)}
    <path d={`${line("inbound")}L484 190L34 190Z`} fill="url(#wash)" />
    <path className="line in-line" d={line("inbound")} /><path className="line out-line" d={line("outbound")} />
    {flow.map((f) => <g key={f.hour} onMouseEnter={() => setAt(f.hour)} onMouseLeave={() => setAt(null)}>
      <rect x={x(f.hour) - 9} y="0" width="18" height="194" fill="transparent" />
      {at === f.hour && <><line className="mark" x1={x(f.hour)} x2={x(f.hour)} y1="8" y2="190" /><circle cx={x(f.hour)} cy={y(f.inbound)} r="4" /><text x={Math.min(x(f.hour) + 8, 400)} y="18">{f.inbound} in, {f.outbound} out</text></>}
      {f.hour % 3 === 0 && <text x={x(f.hour)} y="207" textAnchor="middle">{`${f.hour}`.padStart(2, "0")}</text>}
    </g>)}
  </svg>;
}

function Heat() {
  const cells = useMemo(() => Array.from({ length: 7 * 24 }, (_, i) => Math.round(noise(i) * 4 * (0.4 + 0.6 * Math.sin(((i % 24) / 24) * Math.PI)))), []);
  return <div className="heat" role="img" aria-label="Crane load for each hour of the last seven days">
    {cells.map((level, i) => <i key={i} className={`l${level}`} />)}
  </div>;
}

export default function Board() {
  const berths = useQuery<Berth[]>("berths") ?? [];
  const flow = useQuery<Flow[]>("flow") ?? [];
  const hold = useAction("hold");
  const [kind, setKind] = useState("All");
  const [find, setFind] = useState("");
  if (berths.length === 0 || flow.length === 0) return <main className="board"><p className="note">No shift data. Run “Fill in a sample shift”.</p></main>;
  const shown = berths.filter((b) => (kind === "All" || b.cargo === kind) && b.vessel.toLowerCase().includes(find.toLowerCase()));
  const moves = berths.reduce((sum, b) => sum + b.moves, 0);
  const planned = berths.reduce((sum, b) => sum + b.planned, 0);
  const share = Math.round((moves / planned) * 100);
  const mix = KINDS.map((name) => berths.filter((b) => b.cargo === name).reduce((sum, b) => sum + b.planned, 0));
  return <main className="board">
    <header>
      <h1>Pier 9</h1>
      <p className="shift">Shift B, 06:00 to 18:00</p>
      <p className="live"><i />Live</p>
    </header>
    <section className="stats">
      <Stat label="Moves" value={`${moves}`} unit={`/ ${planned}`} trend={flow.map((f) => f.inbound + f.outbound)} note="112 an hour now" />
      <Stat label="Crane rate" value="31.4" unit="per h" trend={flow.map((f) => f.outbound)} note="Target is 30" />
      <Stat label="Yard fill" value="78" unit="%" trend={flow.map((f) => 100 + f.inbound - f.outbound)} note="Rows C, D near full" />
      <Stat label="Held" value={`${berths.filter((b) => b.held).length}`} unit={berths.filter((b) => b.held).length === 1 ? "ship" : "ships"} trend={[1, 1, 2, 2, 3, 2, 2]} note="Customs, since 09:40" />
    </section>
    <section className="panel flow">
      <h2>Moves by hour</h2>
      <p className="key"><i className="in" />Inbound <i className="out" />Outbound</p>
      <Lines flow={flow} />
    </section>
    <section className="panel ring">
      <h2>Shift plan</h2>
      <div className="dial" style={{ "--share": `${share}%` }} role="img" aria-label={`${share} percent of the plan is done`}><strong>{share}<small>%</small></strong></div>
      <ul>{KINDS.map((name, i) => <li key={name}><span>{name}</span><div className="line"><i style={{ width: `${(mix[i] / Math.max(...mix)) * 100}%` }} /></div><b>{mix[i]}</b></li>)}</ul>
    </section>
    <section className="panel list">
      <h2>Berths</h2>
      <div className="tools">
        {["All", ...KINDS].map((name) => <button key={name} aria-pressed={kind === name} className={kind === name ? "on" : ""} onClick={() => setKind(name)}>{name}</button>)}
        <input aria-label="Find a vessel" placeholder="Find a vessel" value={find} onChange={(event) => setFind(event.target.value ?? "")} />
      </div>
      <div className="table">
        <div className="tr th"><span>Berth</span><span>Vessel</span><span>Cargo</span><span>Progress</span><span>Leaves</span><span /></div>
        {shown.map((b) => <div className={`tr${b.held ? " held" : ""}`} key={b.id}>
          <b>{b.berth}</b><span className="name">{b.vessel}</span><span>{b.cargo}</span>
          <div className="progress"><i style={{ width: `calc((100% - 44px) * ${b.moves / b.planned})` }} /><span>{percent(b)}%</span></div>
          <span>{b.eta}</span>
          <button onClick={() => hold({ id: b.id, held: !b.held })}>{b.held ? "Release" : "Hold"}</button>
        </div>)}
        {shown.length === 0 && <p className="note">No vessel matches.</p>}
      </div>
    </section>
    <section className="panel load"><h2>Crane load, seven days</h2><Heat /></section>
  </main>;
}
