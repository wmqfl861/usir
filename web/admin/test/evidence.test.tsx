// SPDX-License-Identifier: AGPL-3.0-only
// The files in reported messages: what the page says about each, and that it treats what
// the sender wrote as no more than a claim. And the words around them, which no sender,
// type or address can turn or imitate.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { AdminApi } from "../src/api.ts";
import { type EvidenceItem, EvidenceList } from "../src/evidence.tsx";
import {
  COMMON_TEXT as C,
  EVIDENCE_LABELS,
  FILE_TEXT as F,
  formatSize,
  MEDIA_TEXT as M,
} from "../src/strings.ts";
import { called, dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const API = "/_usir/admin/v1";
const REPORT_ID = "r_7Kq2VxZ1aB3cD4eF5gH6jw";
const KEY = {
  key: { kty: "oct", alg: "A256CTR", ext: true, k: "B".repeat(43), key_ops: ["decrypt"] },
  iv: "i0DovxYdJEcAAAAAAAAAAA",
  hashes: { sha256: "ANdt819a8bZl4jKy3Z+jcqtiNICa2y0AW4BBJ/iQRAU" },
  v: "v2",
};
const PICTURE = {
  msgtype: "m.image",
  body: "看这张",
  filename: "cat.jpg",
  file: { ...KEY, url: "mxc://hs2.usir.test/Picture" },
  info: {
    mimetype: "image/jpeg",
    size: 2_400_000,
    thumbnail_file: { ...KEY, url: "mxc://hs2.usir.test/Small" },
    thumbnail_info: { mimetype: "image/webp", size: 9_000 },
  },
};

let root: HTMLElement;
let page: ReturnType<typeof dom>;
let server: FakeServer;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
  page = dom(root);
  server = new FakeServer();
});

afterEach(() => {
  render(null, root);
  root.remove();
});

/** The page with one reported message; its files are what the test looks at. */
function show(
  content: Record<string, unknown>,
  { reportId = null, ...about }: Partial<EvidenceItem> & { reportId?: string | null } = {},
) {
  const item: EvidenceItem = { type: "megolm", status: "verified", content, ...about };
  render(
    <EvidenceList
      evidence={[item]}
      open
      api={new AdminApi(server.fetch)}
      onSessionEnded={() => {}}
      reportId={reportId}
      from={null}
    />,
    root,
  );
}

function files(): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(".attachments > ul > li")];
}

/** The paragraph with what the sender says about a file. */
function stated(file: HTMLElement | undefined): string | undefined {
  const found = [...(file?.querySelectorAll("p") ?? [])].find((p) =>
    p.textContent?.startsWith(F.stated),
  );
  return found?.textContent?.slice(F.stated.length);
}

describe("the files in a reported message", () => {
  it("are listed with what the sender says about them, and none is fetched", () => {
    show(PICTURE);
    expect(root.textContent).toContain(F.inMessage(2));
    expect(root.textContent).toContain(`${F.inMessageHint}${F.thumbnailHint}`);
    const [picture, thumbnail] = files();
    expect(picture?.textContent).toContain(`${F.parts.file} · ${F.encrypted}`);
    expect(stated(picture)).toBe(`cat.jpg image/jpeg ${formatSize(2_400_000)}`);
    expect(picture?.querySelector(".ids")?.textContent).toBe("mxc://hs2.usir.test/Picture");
    expect(thumbnail?.textContent).toContain(`${F.parts.thumbnail} · ${F.encrypted}`);
    expect(stated(thumbnail)).toBe(`image/webp ${formatSize(9_000)}`);
    for (const file of files()) {
      expect(page.buttons(file)).toEqual([F.show, M.quarantine, M.unquarantine, M.delete]);
    }
    expect(root.querySelector("img")).toBeNull();
    expect(server.calls).toEqual([]);
  });

  it("are looked at and quarantined one by one, each under its own address", async () => {
    show(PICTURE);
    const [picture, thumbnail] = files();
    page.click(page.button(F.show, thumbnail));
    expect(await called(server, "POST", `${API}/media/hs2.usir.test/Small/view`)).toEqual({ v: 1 });
    server.answer("POST", `${API}/media/hs2.usir.test/Picture/quarantine`, 200, { v: 1 });
    page.click(page.button(M.quarantine, picture));
    page.submit(picture?.querySelector("form"));
    await page.shows(M.quarantined);
    expect(server.calls).toHaveLength(2);
    expect(files()[1]?.textContent).not.toContain(M.quarantined);
  });

  it("are asked for as they were when the report came in, where this server kept them", async () => {
    show(PICTURE, { reportId: REPORT_ID });
    expect(root.textContent).toContain(`${F.inMessageHint}${F.keptHint}${F.thumbnailHint}`);
    page.click(page.button(F.show, files()[1]));
    expect(await called(server, "POST", `${API}/media/hs2.usir.test/Small/view`)).toEqual({
      v: 1,
      report_id: REPORT_ID,
    });
  });

  it("are opened with the key in the message, whose sender vouches for what comes out", async () => {
    show(PICTURE);
    server.answer("POST", `${API}/media/hs2.usir.test/Picture/view`, 200, new Uint8Array([1, 2]));
    page.click(page.button(F.show, files()[0]));
    await page.shows(F.other);
  });

  it("are not there for a message without any", () => {
    show({ msgtype: "m.text", body: "你好" });
    expect(root.querySelector(".attachments")).toBeNull();
    expect(root.textContent).not.toContain(C.directHint);
  });

  it("are only names in what no server has", () => {
    show({ body: "image.jpg" }, { type: "direct", status: "unverified" });
    expect(root.querySelector("blockquote")?.textContent).toBe("image.jpg");
    expect(root.querySelector(".attachments")).toBeNull();
    expect(root.textContent).toContain(C.directHint);
  });

  it("say when they were sent unencrypted, and nothing for the sender who says nothing", () => {
    show({ msgtype: "m.file", url: "mxc://hs1.usir.test/Plain" });
    expect(files()).toHaveLength(1);
    expect(files()[0]?.textContent).toContain(`${F.parts.file} · ${F.plain}`);
    expect(root.textContent).not.toContain(F.stated);
    expect(root.textContent).not.toContain(F.thumbnailHint);
  });

  it("are no link when the address is another's: the operator's browser goes nowhere", () => {
    show({ msgtype: "m.image", body: "x", url: "https://evil.example/pixel.png" });
    expect(root.textContent).toContain(F.badAddress);
    expect(files()[0]?.querySelector(".ids")?.textContent).toBe("https://evil.example/pixel.png");
    expect(page.buttons()).toEqual([]);
    expect(root.querySelector("a, img")).toBeNull();
  });

  it("have a name that cannot flood the page, nor turn the words around it", () => {
    show({
      ...PICTURE,
      filename: `\u202Egpj.${"😀".repeat(300)}`,
      info: { mimetype: "x".repeat(300) },
    });
    expect(stated(files()[0])).toBe(`[U+202E]gpj.${"😀".repeat(75)}… ${"x".repeat(80)}…`);
    expect(root.textContent).not.toContain("\u202E");
  });
});

describe("who wrote what was reported from a private chat", () => {
  const facts = () => root.querySelector(".meta")?.textContent?.split(" · ");

  it.each([
    ["reported", C.fromReported],
    ["reporter", C.fromReporter],
  ] as const)("is said of each message: %s", (from, said) => {
    show({ body: "加我赚钱" }, { type: "direct", status: "unverified", from });
    expect(facts()).toEqual([EVIDENCE_LABELS.unverified, said]);
  });

  it("is not said of one that has its sender", () => {
    show({ msgtype: "m.text", body: "加我赚钱" }, { sender: "@bob:hs2.usir.test" });
    expect(facts()).toEqual([EVIDENCE_LABELS.verified, C.checkedHere, "@bob:hs2.usir.test"]);
  });
});

describe("the time of what was reported", () => {
  it("may be any number, also one that no browser has a date for", () => {
    const last = 8_640_000_000_000_000;
    show({ msgtype: "m.text", body: "你好" }, { origin_server_ts: last });
    expect(root.querySelector(".meta")?.textContent).toContain("275760年9月");
    for (const about of [
      { origin_server_ts: last + 1 },
      { ts: Number.MAX_SAFE_INTEGER, type: "direct", status: "unverified" },
    ] as const) {
      show({ msgtype: "m.text", body: "你好" }, about);
      expect(root.querySelector(".meta")?.textContent).toContain(` · ${C.noDate}`);
      expect(root.querySelector("blockquote")?.textContent).toBe("你好");
    }
  });
});

describe("the type of what was reported", () => {
  it.each(["m.room.message", "org.usir.dm.msg"])("says nothing for a message (%s)", (type) => {
    show({ msgtype: "m.text", body: "加我赚钱" }, { event_type: type });
    expect(root.textContent).toContain("加我赚钱");
    expect(root.textContent).not.toContain(type);
  });

  it("is there for anything else", () => {
    show({ body: "加我赚钱" }, { event_type: "m.sticker" });
    expect(root.textContent).toContain(" · m.sticker");
  });
});

describe("the words of a sender among those of the page", () => {
  it("cannot turn, hide or imitate anything", () => {
    show(
      {
        body: "* 改后",
        "m.new_content": { body: "改后" },
        "m.relates_to": { rel_type: "m.replace", event_id: `$old\u202E${"y".repeat(700)}` },
        url: "mxc://hs2.usir.test/\u200BPicture",
      },
      { sender: "@\u0430lice\u202E:hs2.usir.test", event_type: "m.room.message\u2067" },
    );
    const text = root.textContent ?? "";
    expect(text).toContain(" · @[U+0430]lice[U+202E]:hs2.usir.test · m.room.message[U+2067]");
    expect(text).toContain(`${C.editOf}$old[U+202E]${"y".repeat(595)}…`);
    expect(files()[0]?.querySelector(".ids")?.textContent).toBe(
      "mxc://hs2.usir.test/[U+200B]Picture",
    );
    expect(root.querySelector("pre")?.textContent).toContain('"$old\\u202eyyy');
    expect(text).not.toMatch(/[\u202E\u2067\u200B]/);
  });
});
