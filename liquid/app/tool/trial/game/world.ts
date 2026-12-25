export type Gate = { x: number; gap: number; passed: boolean };
export type Puff = { x: number; y: number; age: number };
export type World = { y: number; speed: number; gates: Gate[]; puffs: Puff[]; points: number; over: boolean; started: boolean; lift: boolean; travelled: number };

export const WIDTH = 720, HEIGHT = 420, PLANE = 150, GAP = 132;

export const fresh = (): World => ({ y: 190, speed: 0, gates: [0, 1, 2, 3].map((i) => ({ x: 620 + i * 230, gap: 90 + ((i * 97) % 190), passed: false })), puffs: [], points: 0, over: false, started: false, lift: false, travelled: 0 });

export function flap(world: World) {
  if (world.over) return;
  world.started = true;
  world.speed = -265;
  world.puffs.push({ x: PLANE - 24, y: world.y + 8, age: 0 });
}

export function advance(world: World, dt: number) {
  for (const puff of world.puffs) { puff.age += dt; puff.x -= 90 * dt; }
  world.puffs = world.puffs.filter((puff) => puff.age < 0.8);
  if (!world.started || world.over) return;
  const pace = 170 + Math.min(110, world.points * 5);
  world.travelled += pace * dt;
  world.speed += 760 * dt;
  world.y += world.speed * dt;
  for (const gate of world.gates) {
    gate.x -= pace * dt;
    if (!gate.passed && gate.x < PLANE - 40) { gate.passed = true; world.points += 1; }
    if (gate.x < -70) { gate.x += 920; gate.gap = 60 + ((world.points * 83 + 41) % 210); gate.passed = false; }
    const inside = PLANE + 24 > gate.x && PLANE - 22 < gate.x + 58;
    if (inside && (world.y - 9 < gate.gap || world.y + 11 > gate.gap + GAP)) world.over = true;
  }
  if (world.y > HEIGHT - 34 || world.y < 0) world.over = true;
}
