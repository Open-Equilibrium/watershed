import "./list.css";

export default function List() {
  return <main><h2>Sixty rows in a list of its own</h2><ol>{Array.from({ length: 60 }, (_, at) => <li key={at}>Row {at + 1}</li>)}</ol></main>;
}
