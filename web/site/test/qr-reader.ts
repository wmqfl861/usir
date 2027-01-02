// SPDX-License-Identifier: AGPL-3.0-only
// Reads the QR codes that src/qr.ts draws the way a phone does, from the tables of
// ISO/IEC 18004 and not from what the drawing side computes. Strict: where a phone would
// repair a wrong square, this throws.

/** By version, from 1, at level M: blocks of the same size, as [how many, bytes, of them data]. */
const BLOCKS: readonly (readonly (readonly [number, number, number])[])[] = [
  [[1, 26, 16]],
  [[1, 44, 28]],
  [[1, 70, 44]],
  [[2, 50, 32]],
  [[2, 67, 43]],
  [[4, 43, 27]],
  [[4, 49, 31]],
  [
    [2, 60, 38],
    [2, 61, 39],
  ],
  [
    [3, 58, 36],
    [2, 59, 37],
  ],
  [
    [4, 69, 43],
    [1, 70, 44],
  ],
  [
    [1, 80, 50],
    [4, 81, 51],
  ],
  [
    [6, 58, 36],
    [2, 59, 37],
  ],
  [
    [8, 59, 37],
    [1, 60, 38],
  ],
  [
    [4, 64, 40],
    [5, 65, 41],
  ],
  [
    [5, 65, 41],
    [5, 66, 42],
  ],
];

/** By version, from 1: the rows and columns in which the small squares have their middle. */
const SMALL_SQUARES: readonly (readonly number[])[] = [
  [],
  [6, 18],
  [6, 22],
  [6, 26],
  [6, 30],
  [6, 34],
  [6, 22, 38],
  [6, 24, 42],
  [6, 26, 46],
  [6, 28, 50],
  [6, 30, 54],
  [6, 32, 58],
  [6, 34, 62],
  [6, 26, 46, 66],
  [6, 26, 48, 70],
];

/** The 15 bits beside the corners, at level M, by mask. */
const MASK_BITS = [
  "101010000010010",
  "101000100100101",
  "101111001111100",
  "101101101001011",
  "100010111111001",
  "100000011001110",
  "100111110010111",
  "100101010100000",
];

/** The 18 bits that say which version it is, from 7. */
const VERSION_BITS = [
  "000111110010010100",
  "001000010110111100",
  "001001101010011001",
  "001010010011010011",
  "001011101111110110",
  "001100011101100010",
  "001101100001000111",
  "001110011000001101",
  "001111100100101000",
];

const TURNED: readonly ((i: number, j: number) => boolean)[] = [
  (i, j) => (i + j) % 2 === 0,
  (i) => i % 2 === 0,
  (_, j) => j % 3 === 0,
  (i, j) => (i + j) % 3 === 0,
  (i, j) => (Math.trunc(i / 2) + Math.trunc(j / 3)) % 2 === 0,
  (i, j) => ((i * j) % 2) + ((i * j) % 3) === 0,
  (i, j) => (((i * j) % 2) + ((i * j) % 3)) % 2 === 0,
  (i, j) => (((i * j) % 3) + ((i + j) % 2)) % 2 === 0,
];

const LARGE = ["1111111", "1000001", "1011101", "1011101", "1011101", "1000001", "1111111"];
const SMALL = ["11111", "10001", "10101", "10001", "11111"];

/** Powers of 2 in the field that the check bytes are computed in, and their logarithms. */
const POWERS: number[] = [1];
for (let i = 1; i < 255; i += 1) {
  const twice = (POWERS[i - 1] as number) * 2;
  POWERS.push(twice > 255 ? twice ^ 285 : twice);
}
const times = (a: number, b: number) =>
  a === 0 || b === 0 ? 0 : (POWERS[(POWERS.indexOf(a) + POWERS.indexOf(b)) % 255] as number);

function must(holds: boolean, what: string): asserts holds {
  if (!holds) {
    throw new Error(`not a QR code: ${what}`);
  }
}

/** The squares of a drawing: its path, one unit to a square, and the box around it. */
export function squaresOf(path: string, box: string): boolean[][] {
  const [left, top, width, height] = box.split(" ").map(Number) as [number, number, number, number];
  must(left === -4 && top === -4 && width === height, "the light border");
  const size = width - 8;
  const dark = Array.from({ length: size }, () => Array.from({ length: size }, () => false));
  const parts = [...path.matchAll(/M(\d+) (\d+)h(\d+)v1H(\d+)z/g)];
  must(parts.map(([part]) => part).join("") === path, "the path");
  for (const [x = 0, y = 0, length = 0, back = 0] of parts.map((p) => p.slice(1).map(Number))) {
    must(back === x && x + length <= size && y < size, "a line of the path");
    dark[y]?.fill(true, x, x + length);
  }
  return dark;
}

/** What the code says; throws when one of its squares is not as it has to be. */
export function readCode(dark: readonly (readonly boolean[])[]): string {
  const size = dark.length;
  const version = (size - 17) / 4;
  const blocks = BLOCKS[version - 1];
  must(blocks !== undefined && dark.every((row) => row.length === size), "its size");
  const at = (y: number, x: number) => (dark[y]?.[x] ? "1" : "0");
  const known = dark.map((row) => row.map(() => false));
  const see = (y: number, x: number) => {
    const row = known[y];
    if (row !== undefined && x in row) {
      row[x] = true;
      return at(y, x);
    }
    return "";
  };
  /** The squares from here to there are these. */
  const shows = (top: number, left: number, rows: readonly string[], what: string) => {
    for (const [i, row] of rows.entries()) {
      for (const [j, square] of [...row].entries()) {
        const seen = see(top + i, left + j);
        must(seen === "" || seen === square, what);
      }
    }
  };

  const light = "0".repeat(9);
  const corner = [light, ...LARGE.map((row) => `0${row}0`), light];
  shows(-1, -1, corner, "a corner");
  shows(-1, size - 8, corner, "a corner");
  shows(size - 8, -1, corner, "a corner");
  for (let i = 8; i < size - 8; i += 1) {
    shows(6, i, [String((i + 1) % 2)], "the dotted lines");
    shows(i, 6, [String((i + 1) % 2)], "the dotted lines");
  }
  const places = SMALL_SQUARES[version - 1] ?? [];
  const last = places.length - 1;
  for (const [i, y] of places.entries()) {
    for (const [j, x] of places.entries()) {
      if (!(i === 0 && j === 0) && !(i === 0 && j === last) && !(i === last && j === 0)) {
        shows(y - 2, x - 2, SMALL, "a small square");
      }
    }
  }
  if (version >= 7) {
    let [above, beside] = ["", ""];
    for (let i = 5; i >= 0; i -= 1) {
      for (let j = size - 9; j >= size - 11; j -= 1) {
        above += see(i, j);
        beside += see(j, i);
      }
    }
    must(above === VERSION_BITS[version - 7] && beside === above, "its version");
  }

  // The bits of the mask, the first one first: around the corner, and along the two others.
  const around = [0, 1, 2, 3, 4, 5, 7, 8].map((j) => see(8, j));
  around.push(...[7, 5, 4, 3, 2, 1, 0].map((i) => see(i, 8)));
  const along = [1, 2, 3, 4, 5, 6, 7].map((i) => see(size - i, 8));
  along.push(...[8, 7, 6, 5, 4, 3, 2, 1].map((j) => see(8, size - j)));
  const mask = MASK_BITS.indexOf(around.join(""));
  must(mask !== -1 && along.join("") === around.join(""), "its mask");
  must(see(size - 8, 8) === "1", "the square that is always dark");

  let bits = "";
  const columns = Array.from({ length: size - 1 }, (_, i) => size - 1 - i);
  const pairs = columns.map((j) => (j > 6 ? j : j - 1)).filter((_, i) => i % 2 === 0);
  for (const [turn, right] of pairs.entries()) {
    for (let step = 0; step < size; step += 1) {
      const i = turn % 2 === 0 ? size - 1 - step : step;
      for (const j of [right, right - 1]) {
        if (known[i]?.[j] === false) {
          bits += (at(i, j) === "1") !== TURNED[mask]?.(i, j) ? "1" : "0";
        }
      }
    }
  }
  const sizes = blocks.flatMap(([count, all, data]) => Array(count).fill([all, data]));
  const bytes = (bits.match(/.{8}/g) ?? []).map((byte) => Number.parseInt(byte, 2));
  must(bytes.length === sizes.reduce((sum, [all]) => sum + all, 0), "its number of bytes");
  const read: number[][] = sizes.map(() => []);
  const longest = Math.max(...sizes.map(([, data]) => data));
  for (let i = 0; i < longest; i += 1) {
    for (const [n, [, data]] of sizes.entries()) {
      if (i < data) {
        read[n]?.push(bytes.shift() as number);
      }
    }
  }
  const data = read.flat();
  while (bytes.length > 0) {
    for (const block of read) {
      block.push(bytes.shift() as number);
    }
  }
  for (const [n, block] of read.entries()) {
    const [all, ofData] = sizes[n];
    for (let i = 0; i < all - ofData; i += 1) {
      const rest = block.reduce((sum, byte) => times(sum, POWERS[i] as number) ^ byte, 0);
      must(rest === 0, "its check bytes");
    }
  }

  const all = data.map((byte) => byte.toString(2).padStart(8, "0")).join("");
  const start = version < 10 ? 12 : 20;
  must(all.startsWith("0100"), "that it has bytes");
  const end = start + Number.parseInt(all.slice(4, start), 2) * 8;
  must(end <= all.length, "its length");
  const padding = all.slice(end);
  const ends = padding.slice(0, 4 + ((4 - (end % 8) + 8) % 8));
  const filled = "1110110000010001".repeat(300).slice(0, padding.length - ends.length);
  must(!ends.includes("1") && padding === ends + filled, "what follows the text");
  const text = all.slice(start, end).match(/.{8}/g) ?? [];
  const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
  return decoder.decode(Uint8Array.from(text, (byte) => Number.parseInt(byte, 2)));
}
