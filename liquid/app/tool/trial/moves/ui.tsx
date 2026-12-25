import { useRef, useState } from "liquid:app";
import "./moves.css";

export default function Moves() {
  const [turned, setTurned] = useState(false);
  const [open, setOpen] = useState(false);
  const [wide, setWide] = useState("?");
  const box = useRef<HTMLDivElement>(null);
  const names = turned ? ["three", "two", "one"] : ["one", "two", "three"];
  return <main>
    <button onClick={() => setWide(String(Math.round(box.current!.getBoundingClientRect().width)))}>Measure {wide}</button>
    <button onClick={() => setOpen(true)}>Open</button>
    <div ref={box} className="box" onPointerDown={() => setTurned(!turned)}>Turn the rows</div>
    {names.map((name) => <section key={name}><input aria-label={name} defaultValue={name} /><ol>{Array.from({ length: 20 }, (_, at) => <li key={at}>{name} {at}</li>)}</ol></section>)}
    <dialog open={open} onClose={() => setOpen(false)} onCancel={() => setOpen(false)}><p>A dialog of the App</p><button onClick={() => setOpen(false)}>Close</button></dialog>
  </main>;
}
