import { useState } from "liquid:app";

export default function Endless() {
  const [count] = useState(4000);
  return <canvas animate width={700} height={400} draw={(c: CanvasRenderingContext2D, frame: { time: number }) => {
    c.shadowBlur = 40;
    c.shadowColor = "teal";
    for (let at = 0; at < count; at++) {
      c.fillStyle = `hsl(${(at + frame.time * 50) % 360} 60% 50% / 30%)`;
      c.beginPath();
      c.arc(350 + Math.sin(at + frame.time) * 200, 200, 190, 0, Math.PI * 2);
      c.fill();
    }
  }} />;
}
