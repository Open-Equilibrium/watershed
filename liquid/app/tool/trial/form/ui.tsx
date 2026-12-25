import { useAction, useQuery, useRef, useState } from "liquid:app";
import "./form.css";

type Row = { id: string; person: string; email: string; trip: string; leaves: string; nights: number; rail: boolean; reason: string };
const EMPTY = { person: "", email: "", trip: "", leaves: "", nights: "1", rail: false, reason: "" };
type Draft = typeof EMPTY;

function faults(draft: Draft): Partial<Record<keyof Draft, string>> {
  const found: Partial<Record<keyof Draft, string>> = {};
  if (draft.person.trim() === "") found.person = "Enter who travels.";
  if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(draft.email)) found.email = "Enter an email address, such as name@example.org.";
  if (draft.trip === "") found.trip = "Choose a kind of trip.";
  if (draft.leaves === "") found.leaves = "Choose a day.";
  if (!(Number(draft.nights) >= 1)) found.nights = "At least one night.";
  return found;
}

export default function Request() {
  const rows = useQuery<Row[]>("requests") ?? [];
  const add = useAction("add");
  const [draft, setDraft] = useState(EMPTY);
  const [tried, setTried] = useState(false);
  const [said, setSaid] = useState("");
  const first = useRef<HTMLInputElement>(null);
  const wrong = tried ? faults(draft) : {};
  const set = (name: keyof Draft, value: string | boolean) => { setDraft((old) => ({ ...old, [name]: value })); setSaid(""); };
  const send = async () => {
    setTried(true);
    if (Object.keys(faults(draft)).length > 0) { setSaid("Some fields need a look."); return; }
    await add({ ...draft, nights: Number(draft.nights) });
    setDraft(EMPTY);
    setTried(false);
    setSaid("Request saved.");
    first.current?.focus();
  };
  const field = (name: "person" | "email" | "leaves" | "nights", label: string, type: string) => <label className={wrong[name] ? "field wrong" : "field"}>
    <span>{label}</span>
    <input ref={name === "person" ? first : undefined} type={type} value={draft[name]} aria-invalid={Boolean(wrong[name])} onChange={(event) => set(name, event.target.value)} />
    {wrong[name] && <small role="alert">{wrong[name]}</small>}
  </label>;
  return <div className="request">
    <form onSubmit={(event) => { event.preventDefault(); void send(); }} noValidate>
      <h2>Ask for a trip</h2>
      <div className="pair">{field("person", "Who travels", "text")}{field("email", "Email", "email")}</div>
      <div className="three">
        <label className={wrong.trip ? "field wrong" : "field"}><span>Kind of trip</span>
          <select value={draft.trip} onChange={(event) => set("trip", event.target.value)}><option value="">Choose</option><option>Conference</option><option>Customer</option><option>Training</option></select>
          {wrong.trip && <small role="alert">{wrong.trip}</small>}
        </label>
        {field("leaves", "Leaves on", "date")}{field("nights", "Nights", "number")}
      </div>
      <label className="field"><span>Reason</span><textarea rows={3} value={draft.reason} onChange={(event) => set("reason", event.target.value)} /></label>
      <label className="tick"><input type="checkbox" checked={draft.rail} onChange={(event) => set("rail", event.target.checked)} /> Go by train</label>
      <footer><button type="submit">Send request</button><button type="button" className="quiet" onClick={() => { setDraft(EMPTY); setTried(false); }}>Clear</button><output>{said}</output></footer>
    </form>
    <table><thead><tr><th>Who</th><th>Trip</th><th>Leaves</th><th>Nights</th></tr></thead>
      <tbody>{rows.map((row) => <tr key={row.id}><td>{row.person}</td><td>{row.trip}</td><td>{row.leaves}</td><td>{row.nights}</td></tr>)}</tbody></table>
  </div>;
}
