// @vitest-environment node
// SPDX-License-Identifier: AGPL-3.0-only
// The QR codes of src/qr.ts, read back from the drawing by test/qr-reader.ts.

import { describe, expect, it } from "vitest";
import { codeBox, codePath, qrCode } from "../src/qr.ts";
import { readCode, squaresOf } from "./qr-reader.ts";

const LINK = "https://usir.example/c#hs1.usir.test/!t7QH-LvpYdY6kr-pfP1VIL21NUAbREtZSq-WM3eiiFY/";
const ofLength = (length: number) => LINK.repeat(Math.ceil(length / LINK.length)).slice(0, length);

/** The longest text that each size of code has room for, in bytes. */
const ROOM = [14, 26, 42, 62, 84, 106, 122, 152, 180, 213, 251, 287, 331, 362, 412];

function coded(text: string): boolean[][] {
  const squares = qrCode(text);
  if (squares === null) {
    throw new Error("no room");
  }
  return squares;
}

const read = (squares: boolean[][]) => readCode(squaresOf(codePath(squares), codeBox(squares)));

describe("a code says what it was made from", () => {
  it.each(ROOM.map((room, i) => [i + 1, room] as const))(
    "version %i, full and with the least in it",
    (version, room) => {
      const least = (ROOM[version - 2] ?? -1) + 1;
      for (const length of [least, room - 1, room]) {
        const squares = coded(ofLength(length));
        expect(squares).toHaveLength(17 + 4 * version);
        expect(read(squares)).toBe(ofLength(length));
      }
    },
  );

  it("in any script", () => {
    expect(read(coded("https://usir.example/#读书会 📖"))).toBe("https://usir.example/#读书会 📖");
  });

  it("whichever of the eight patterns goes over it", () => {
    const patterns = new Set<string>();
    for (let length = 0; length < 64; length += 1) {
      const squares = coded(ofLength(length));
      expect(read(squares)).toBe(ofLength(length));
      patterns.add([2, 3, 4].map((x) => (squares[8]?.[x] ? 1 : 0)).join(""));
    }
    expect(patterns.size).toBe(8);
  });
});

it("is, square by square, what another program makes of the same text (segno 1.6.6)", () => {
  const rows = coded("usir.example/c").map((row) => row.map((d) => (d ? "#" : ".")).join(""));
  expect(rows).toEqual([
    "#######.##.#..#######",
    "#.....#.....#.#.....#",
    "#.###.#.#####.#.###.#",
    "#.###.#....#..#.###.#",
    "#.###.#...###.#.###.#",
    "#.....#.##....#.....#",
    "#######.#.#.#.#######",
    ".........#.##........",
    "#.#...##..###..#..#.#",
    "..#....#..#.#...#..##",
    "..##.######.#.#.#...#",
    ".##.##.....###...#.#.",
    "##.####.##...#.#.#..#",
    "........#.#.#####.###",
    "#######.#####.#.#.#.#",
    "#.....#...##.#.#.#..#",
    "#.###.#...#.#...#....",
    "#.###.#..#..#...#....",
    "#.###.#.#...###.##.##",
    "#.....#......#..#....",
    "#######.#.#..#...#..#",
  ]);
});

it("there is none for a text without room in the largest", () => {
  expect(qrCode(ofLength(413))).toBeNull();
  // Bytes count, not characters.
  expect(qrCode("读".repeat(138))).toBeNull();
});

it("the reader of these tests notices any square that is not as it was drawn", () => {
  const squares = coded("usir");
  for (const row of squares) {
    for (const x of row.keys()) {
      row[x] = !row[x];
      expect(() => readCode(squares)).toThrow("not a QR code");
      row[x] = !row[x];
    }
  }
  expect(readCode(squares)).toBe("usir");
});
