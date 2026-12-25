import { useAction, useQuery, useRef, useState, type Frame } from "liquid:app";
import "./game.css";
import paper from "./paper.png";
import { advance, flap, fresh, GAP, HEIGHT, PLANE, WIDTH, type World } from "./world";

const INK = "#2b2a4c", CORAL = "#ef6a4c", MUSTARD = "#f2b134", TEAL = "#4d9a91", CREAM = "#f6ecd6";

function hill(c: CanvasRenderingContext2D, shift: number, base: number, tall: number, wide: number, colour: string) {
  c.fillStyle = colour;
  c.beginPath();
  c.moveTo(0, HEIGHT);
  for (let x = 0; x <= WIDTH; x += 24) c.lineTo(x, base - tall * (0.5 + 0.5 * Math.sin((x + shift) / wide) * Math.cos((x + shift) / (wide * 2.7))));
  c.lineTo(WIDTH, HEIGHT);
  c.fill();
}

function reeds(c: CanvasRenderingContext2D, x: number, from: number, to: number, up: boolean) {
  c.fillStyle = TEAL;
  c.beginPath();
  c.roundRect(x, from, 58, to - from, 8);
  c.fill();
  c.fillStyle = "rgb(43 42 76 / 22%)";
  for (let line = 10; line < 58; line += 13) c.fillRect(x + line, from, 3, to - from);
  c.fillStyle = MUSTARD;
  c.beginPath();
  c.roundRect(x - 7, up ? from : to - 18, 72, 18, 6);
  c.fill();
}

function paint(c: CanvasRenderingContext2D, world: World, time: number) {
  c.fillStyle = CREAM;
  c.fillRect(0, 0, WIDTH, HEIGHT);
  c.fillStyle = CORAL;
  c.beginPath();
  c.arc(540, 130, 62, 0, Math.PI * 2);
  c.fill();
  hill(c, world.travelled * 0.12, 330, 110, 150, "#e9c9a0");
  hill(c, world.travelled * 0.3 + 300, 370, 90, 110, "#8fb8a4");
  for (const gate of world.gates) {
    reeds(c, gate.x, -10, gate.gap, false);
    reeds(c, gate.x, gate.gap + GAP, HEIGHT, true);
  }
  c.fillStyle = INK;
  c.fillRect(0, HEIGHT - 24, WIDTH, 24);
  for (const puff of world.puffs) {
    c.globalAlpha = 1 - puff.age / 0.8;
    c.fillStyle = "#ffffff";
    c.beginPath();
    c.arc(puff.x, puff.y, 5 + puff.age * 16, 0, Math.PI * 2);
    c.fill();
  }
  c.globalAlpha = 1;
  c.save();
  c.translate(PLANE, world.y + (world.started ? 0 : Math.sin(time * 3) * 7));
  c.rotate(world.over ? 0.9 : Math.max(-0.45, Math.min(0.7, world.speed / 620)));
  c.fillStyle = "#ffffff";
  c.strokeStyle = INK;
  c.lineWidth = 2.5;
  c.lineJoin = "round";
  c.beginPath();
  c.moveTo(30, 0); c.lineTo(-24, -17); c.lineTo(-13, 1); c.closePath();
  c.fill(); c.stroke();
  c.fillStyle = MUSTARD;
  c.beginPath();
  c.moveTo(30, 0); c.lineTo(-13, 1); c.lineTo(-18, 14); c.closePath();
  c.fill(); c.stroke();
  c.restore();
  c.globalAlpha = 0.5;
  c.globalCompositeOperation = "multiply";
  for (let x = 0; x < WIDTH; x += 240) for (let y = 0; y < HEIGHT; y += 240) c.drawImage(paper, x, y, 240, 240);
  c.globalCompositeOperation = "source-over";
  c.globalAlpha = 1;
}

export default function Game() {
  const world = useRef(fresh());
  const [points, setPoints] = useState(0);
  const [phase, setPhase] = useState<"ready" | "flying" | "over">("ready");
  const best = useQuery<{ player: string; points: number }[]>("best") ?? [];
  const save = useAction("score");

  const press = () => {
    if (world.current.over) { world.current = fresh(); setPoints(0); setPhase("ready"); return; }
    flap(world.current);
    setPhase("flying");
  };
  const draw = (c: CanvasRenderingContext2D, { time, dt, width }: Frame) => {
    advance(world.current, dt);
    c.scale(width / WIDTH, width / WIDTH);
    paint(c, world.current, time);
    setPoints(world.current.points);
    if (world.current.over && phase === "flying") setPhase("over");
  };

  return <main className="desk" tabIndex={0} aria-label="Paper plane game. Press space to flap." onKeyDown={(event) => { if (event.key === " " && !event.repeat) press(); }}>
    <div className="screen" onPointerDown={press}>
      <canvas className="stage" draw={draw} animate aria-label={`Game, ${points} gates passed`} />
      <div className="points" key={points}>{points}</div>
      {phase === "ready" && <div className="card"><h1>Paper Plane</h1><p>Click or press space to flap. Slip through the reeds.</p></div>}
      {phase === "over" && <div className="card over"><h1>Crumpled!</h1><p>You passed {points} {points === 1 ? "gate" : "gates"}. Click for a new sheet.</p></div>}
    </div>
    <aside>
      <h2>Best flights</h2>
      <ol>{best.map((row, i) => <li key={i}><span>{row.player}</span><b>{row.points}</b></li>)}</ol>
      <button disabled={phase !== "over" || points === 0} onClick={() => save({ player: "You", points }).then(press)}>Pin my flight</button>
    </aside>
  </main>;
}
