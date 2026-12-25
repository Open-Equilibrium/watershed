import "./motion.css";

export default function Motion() {
  return <main>{Array.from({ length: 40 }, (_, at) => <i key={at} style={{ animationDelay: `${at * -90}ms`, left: `${(at % 10) * 10}%`, top: `${Math.floor(at / 10) * 25}%` }} />)}</main>;
}
