import "./heavy.css";

export default function Heavy() {
  return <main>{Array.from({ length: 60 }, (_, at) => <div key={at} style={{ animationDelay: `${at * -37}ms` }}>{at}</div>)}</main>;
}
