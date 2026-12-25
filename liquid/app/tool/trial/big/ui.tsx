import { useState } from "liquid:app";
import "./big.css";

export default function Big() {
  const [turn, setTurn] = useState(0);
  return <main><button onClick={() => setTurn(turn + 1)}>Change all {turn}</button>
    <div className="cells">{Array.from({ length: 1400 }, (_, at) => <p key={at}><b>{(at * 7919 + turn * 104729) % 9973}</b> of row {at} after {turn} changes, a line of ordinary length</p>)}</div>
  </main>;
}
