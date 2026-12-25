import { useState } from "liquid:app";
import "./hostile.css";

const evil = `</style><script>window.taken = 1</script><img src=x onerror="window.taken = 2">`;
export default function Hostile() {
  const [name, setName] = useState(evil);
  return <main title={evil} aria-label={evil}>
    <p>{evil}</p><p id="constructor" className={evil} data-evil={evil}>{"<b>not bold</b>"}</p>
    <input value={name} onChange={(event) => setName(event.target.value)} />
    <a href="https://127.0.0.1:1/link">A link</a>
    <svg width="40" height="40"><title>{evil}</title><text x="0" y="20">{evil}</text></svg>
  </main>;
}
