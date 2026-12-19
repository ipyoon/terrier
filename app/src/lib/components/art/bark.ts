/** Positions use the coordinates of `scottylabs-dog-only.svg`, where the dog's mouth faces right. */
export type Point = { x: number; y: number };

/** A code symbol: an outline centered on 0,0 and the place and angle it rests at. */
export type Glyph = Point & { shape: string; turn: number };

export type Body = Point & {
  vx: number;
  vy: number;
  /** Seconds until the symbol leaves the mouth. */
  wait: number;
};

export const MOUTH: Point = { x: 585, y: 385 };

const shapes = {
  angle: "M-24-46 28 0-24 46",
  asterisk: "M0-50V50M-43-25 43 25M-43 25 43-25",
  brace: "M28-66H14Q-2-66-2-50V-18Q-2 0-22 0Q-2 0-2 18V50Q-2 66 14 66H28",
  bracket: "M24-64H-18V64H24",
  dot: "M-7 0a7 7 0 1 0 14 0a7 7 0 1 0-14 0",
  equals: "M-48-22H48M-48 22H48",
  paren: "M-16-74Q40 0-16 74",
  plus: "M0-50V50M-50 0H50",
  wave: "M-30-34Q0 0-30 34M8-52Q54 0 8 52",
};

/** The first three sit where letters passed to `Bark` appear. */
export const glyphs: Glyph[] = [
  { shape: shapes.plus, x: 770, y: 206, turn: 16 },
  { shape: shapes.equals, x: 880, y: 336, turn: -54 },
  { shape: shapes.asterisk, x: 790, y: 474, turn: 8 },
  { shape: shapes.wave, x: 694, y: 336, turn: -24 },
  { shape: shapes.asterisk, x: 602, y: 160, turn: 10 },
  { shape: shapes.dot, x: 478, y: 206, turn: 0 },
  { shape: shapes.bracket, x: 738, y: 78, turn: 76 },
  { shape: shapes.asterisk, x: 916, y: 158, turn: 22 },
  { shape: shapes.dot, x: 1016, y: 236, turn: 0 },
  { shape: shapes.paren, x: 994, y: 396, turn: 10 },
  { shape: shapes.angle, x: 690, y: 584, turn: -16 },
  { shape: shapes.brace, x: 886, y: 604, turn: 12 },
  { shape: shapes.plus, x: 1000, y: 552, turn: 40 },
  { shape: shapes.dot, x: 788, y: 636, turn: 0 },
];

const STIFFNESS = 62;
const DAMPING = 9;
const STAGGER = 0.035;
const REACH = 130;
const PUSH = 5200;

/** Every symbol waiting in the dog's mouth, about to leave one after another. */
export function loaded(): Body[] {
  return glyphs.map((_, index) => ({ ...MOUTH, vx: 0, vy: 0, wait: index * STAGGER }));
}

export function atRest(): Body[] {
  return glyphs.map(({ x, y }) => ({ x, y, vx: 0, vy: 0, wait: 0 }));
}

/** Moves a symbol along its spring, pushed away from the pointer when that is close. */
export function advance(body: Body, home: Point, pointer: Point | null, seconds: number): Body {
  if (body.wait > 0) return { ...body, wait: body.wait - seconds };

  let ax = (home.x - body.x) * STIFFNESS - body.vx * DAMPING;
  let ay = (home.y - body.y) * STIFFNESS - body.vy * DAMPING;

  if (pointer) {
    const dx = body.x - pointer.x;
    const dy = body.y - pointer.y;
    const distance = Math.hypot(dx, dy);

    if (distance > 0 && distance < REACH) {
      const push = (PUSH * (1 - distance / REACH)) / distance;
      ax += dx * push;
      ay += dy * push;
    }
  }

  const vx = body.vx + ax * seconds;
  const vy = body.vy + ay * seconds;

  return { x: body.x + vx * seconds, y: body.y + vy * seconds, vx, vy, wait: 0 };
}

/** Whether a symbol moved too little to see between two frames. */
export function settled(before: Body, after: Body): boolean {
  return (
    after.wait <= 0 &&
    Math.hypot(after.x - before.x, after.y - before.y) < 0.02 &&
    Math.hypot(after.vx, after.vy) < 1
  );
}

/** Symbols grow as they leave the mouth and turn as they travel. */
export function placement(body: Body, glyph: Glyph): string {
  const travelled = Math.hypot(body.x - MOUTH.x, body.y - MOUTH.y);
  const size = Math.min(1, travelled / (Math.hypot(glyph.x - MOUTH.x, glyph.y - MOUTH.y) * 0.75));
  const turn = glyph.turn + (body.x - glyph.x) * 0.3;

  return `translate(${body.x.toFixed(2)} ${body.y.toFixed(2)}) rotate(${turn.toFixed(2)}) scale(${size.toFixed(3)})`;
}
