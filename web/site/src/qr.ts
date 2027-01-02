// SPDX-License-Identifier: AGPL-3.0-only
// QR codes (ISO/IEC 18004) of the links that this website shows to the camera of a phone.
// Only what links need: bytes, and the error correction level M, which survives a stain
// over a seventh of the code. Version 15 is the largest and has room for 412 bytes.

/** By version, from 1: the check bytes of each block, and how many blocks there are. */
const CHECKS = [10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24];
const BLOCKS = [1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10];

/** The dark squares by row and column, and which of them are not for data. */
interface Grid {
  dark: boolean[][];
  fixed: boolean[][];
}

const range = (length: number): number[] => Array.from({ length }, (_, i) => i);
const bit = (bits: number, i: number): boolean => ((bits >>> i) & 1) === 1;

/** What the eight masks turn around, by row and column. */
const MASKS: readonly ((y: number, x: number) => boolean)[] = [
  (y, x) => (y + x) % 2 === 0,
  (y) => y % 2 === 0,
  (_, x) => x % 3 === 0,
  (y, x) => (y + x) % 3 === 0,
  (y, x) => (Math.floor(y / 2) + Math.floor(x / 3)) % 2 === 0,
  (y, x) => ((y * x) % 2) + ((y * x) % 3) === 0,
  (y, x) => (((y * x) % 2) + ((y * x) % 3)) % 2 === 0,
  (y, x) => (((y + x) % 2) + ((y * x) % 3)) % 2 === 0,
];

/** A number with the check bits behind it that say when it is read wrongly. */
function withCheckBits(value: number, count: number, divisor: number): number {
  let rest = value;
  for (let i = 0; i < count; i += 1) {
    rest = (rest << 1) ^ (bit(rest, count - 1) ? divisor : 0);
  }
  return (value << count) | rest;
}

function put(grid: Grid, y: number, x: number, dark: boolean): void {
  const row = grid.dark[y];
  const fixed = grid.fixed[y];
  if (row !== undefined && fixed !== undefined && x in row) {
    row[x] = dark;
    fixed[x] = true;
  }
}

/** Rings around a square, out to `reach`: all are dark but those at these distances. */
function rings(grid: Grid, y: number, x: number, reach: number, light: readonly number[]): void {
  for (let dy = -reach; dy <= reach; dy += 1) {
    for (let dx = -reach; dx <= reach; dx += 1) {
      put(grid, y + dy, x + dx, !light.includes(Math.max(Math.abs(dy), Math.abs(dx))));
    }
  }
}

/** Which mask was used: twice, beside the large squares in the corners. */
function putMask(grid: Grid, mask: number): void {
  const size = grid.dark.length;
  // The two bits before the mask's are those of level M, both 0.
  const bits = withCheckBits(mask, 10, 0x537) ^ 0x5412;
  for (const i of range(15)) {
    const near = i < 6 ? i : i < 8 ? i + 1 : 14 - i;
    if (i < 8) {
      put(grid, near, 8, bit(bits, i));
      put(grid, 8, size - 1 - i, bit(bits, i));
    } else {
      put(grid, 8, i === 8 ? 7 : near, bit(bits, i));
      put(grid, size - 15 + i, 8, bit(bits, i));
    }
  }
  put(grid, size - 8, 8, true);
}

/** A code of this version without its data. */
function empty(version: number): Grid {
  const size = 17 + 4 * version;
  const grid = {
    dark: range(size).map(() => range(size).map(() => false)),
    fixed: range(size).map(() => range(size).map(() => false)),
  };
  for (const i of range(size)) {
    put(grid, 6, i, i % 2 === 0);
    put(grid, i, 6, i % 2 === 0);
  }
  if (version > 1) {
    const count = Math.floor(version / 7) + 2;
    const step = Math.ceil((size - 13) / (2 * count - 2)) * 2;
    const places = [6, ...range(count - 1).map((i) => size - 7 - i * step)];
    // Three of the places belong to the large squares in the corners.
    const taken = [`6 6`, `6 ${size - 7}`, `${size - 7} 6`];
    for (const y of places) {
      for (const x of places.filter((place) => !taken.includes(`${y} ${place}`))) {
        rings(grid, y, x, 2, [1]);
      }
    }
  }
  for (const [y, x] of [
    [3, 3],
    [3, size - 4],
    [size - 4, 3],
  ] as const) {
    rings(grid, y, x, 4, [2, 4]);
  }
  if (version >= 7) {
    const bits = withCheckBits(version, 12, 0x1f25);
    for (const i of range(18)) {
      put(grid, Math.floor(i / 3), size - 11 + (i % 3), bit(bits, i));
      put(grid, size - 11 + (i % 3), Math.floor(i / 3), bit(bits, i));
    }
  }
  putMask(grid, 0);
  return grid;
}

/** The product of two bytes, as Reed-Solomon codes of QR codes have it. */
function times(a: number, b: number): number {
  let product = 0;
  for (let i = 7; i >= 0; i -= 1) {
    product = (product << 1) ^ (bit(product, 7) ? 0x11d : 0) ^ (bit(b, i) ? a : 0);
  }
  return product;
}

/** The check bytes of a block: the rest of dividing it by (x - 1)(x - 2)(x - 4)… */
function checksOf(block: readonly number[], count: number): number[] {
  let divisor = [1];
  let root = 1;
  for (let i = 0; i < count; i += 1) {
    const last = divisor;
    divisor = [...last, 0].map((value, at) => value ^ times(last[at - 1] ?? 0, root));
    root = times(root, 2);
  }
  const rest = [...block, ...range(count).map(() => 0)];
  for (const i of block.keys()) {
    const factor = rest[i] as number;
    for (const [at, value] of divisor.entries()) {
      rest[i + at] = (rest[i + at] as number) ^ times(value, factor);
    }
  }
  return rest.slice(block.length);
}

/** The bytes of the code in the order in which they are drawn, or null without room. */
function codewords(text: Uint8Array, version: number, room: number): number[] | null {
  const count = BLOCKS[version - 1] as number;
  const checks = CHECKS[version - 1] as number;
  const forData = room - count * checks;
  const lengthBits = version < 10 ? 8 : 16;
  const bits = [0, 1, 0, 0];
  const push = (value: number, length: number) => {
    for (let i = length - 1; i >= 0; i -= 1) {
      bits.push(bit(value, i) ? 1 : 0);
    }
  };
  push(text.length, lengthBits);
  for (const byte of text) {
    push(byte, 8);
  }
  if (bits.length > forData * 8) {
    return null;
  }
  push(0, Math.min(4, forData * 8 - bits.length));
  push(0, (8 - (bits.length % 8)) % 8);
  const data = range(bits.length / 8).map((i) =>
    bits.slice(i * 8, i * 8 + 8).reduce((byte, value) => byte * 2 + value, 0),
  );
  for (let i = 0; data.length < forData; i += 1) {
    data.push(i % 2 === 0 ? 0xec : 0x11);
  }
  // The last blocks have a byte more when the data does not divide evenly.
  const short = Math.floor(forData / count);
  const shorter = count - (forData % count);
  const blocks = range(count).map((i) => {
    const start = i * short + Math.max(0, i - shorter);
    return data.slice(start, start + short + (i < shorter ? 0 : 1));
  });
  const byTurns = (lists: number[][]): number[] =>
    range(Math.max(...lists.map((list) => list.length))).flatMap((i) =>
      lists.flatMap((list) => list.slice(i, i + 1)),
    );
  return [...byTurns(blocks), ...byTurns(blocks.map((block) => checksOf(block, checks)))];
}

/** Two columns at a time from the right, up and down by turns. */
function putData(grid: Grid, bytes: readonly number[]): void {
  const size = grid.dark.length;
  let i = 0;
  let up = true;
  for (let right = size - 1; right > 0; right -= right === 8 ? 3 : 2) {
    for (const step of range(size)) {
      const y = up ? size - 1 - step : step;
      for (const x of [right, right - 1]) {
        if (grid.fixed[y]?.[x] === false) {
          (grid.dark[y] as boolean[])[x] = bit(bytes[i >>> 3] ?? 0, 7 - (i % 8));
          i += 1;
        }
      }
    }
    up = !up;
  }
}

/** How hard the code is to read: long lines, blocks, what looks like a corner, one colour. */
function penalty(dark: readonly (readonly boolean[])[]): number {
  const size = dark.length;
  const line = (squares: readonly boolean[]) => squares.map((d) => (d ? "1" : "0")).join("");
  const rows = dark.map(line);
  const columns = range(size).map((x) => line(dark.map((row) => row[x] === true)));
  let points = 0;
  for (const squares of [...rows, ...columns]) {
    for (const run of squares.match(/0{5,}|1{5,}/g) ?? []) {
      points += run.length - 2;
    }
    const bordered = `0000${squares}0000`;
    points += 40 * (bordered.match(/00001011101|1011101(?=0000)/g) ?? []).length;
  }
  for (const y of range(size - 1)) {
    for (const x of range(size - 1)) {
      const two = [rows[y]?.slice(x, x + 2), rows[y + 1]?.slice(x, x + 2)].join("");
      points += two === "0000" || two === "1111" ? 3 : 0;
    }
  }
  const share = ((rows.join("").match(/1/g)?.length ?? 0) * 100) / (size * size);
  return points + 10 * Math.floor(Math.abs(share - 50) / 5);
}

/**
 * The QR code of a text: its dark squares by row and column, without the light border of
 * four that it needs around it. Null when the text is too long.
 */
export function qrCode(text: string): boolean[][] | null {
  const bytes = new TextEncoder().encode(text);
  for (const version of range(CHECKS.length).map((i) => i + 1)) {
    const grid = empty(version);
    const room = Math.floor(grid.fixed.flat().filter((fixed) => !fixed).length / 8);
    const drawn = codewords(bytes, version, room);
    if (drawn === null) {
      continue;
    }
    putData(grid, drawn);
    const masked = MASKS.map((turns, mask) => {
      const dark = grid.dark.map((row, y) =>
        row.map((d, x) => (grid.fixed[y]?.[x] === true ? d : d !== turns(y, x))),
      );
      putMask({ dark, fixed: grid.fixed }, mask);
      return dark;
    });
    const points = masked.map(penalty);
    return masked[points.indexOf(Math.min(...points))] ?? null;
  }
  return null;
}

/** What a drawing of the code shows, one unit to a square: the code and its light border. */
export function codeBox({ length }: readonly unknown[]): string {
  return `-4 -4 ${length + 8} ${length + 8}`;
}

/** The dark squares in such a drawing. */
export function codePath(dark: readonly (readonly boolean[])[]): string {
  return dark
    .flatMap((row, y) =>
      row.map((d, x) => {
        if (!d || row[x - 1] === true) {
          return "";
        }
        const end = row.indexOf(false, x);
        return `M${x} ${y}h${(end === -1 ? row.length : end) - x}v1H${x}z`;
      }),
    )
    .join("");
}
