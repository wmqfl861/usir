// SPDX-License-Identifier: AGPL-3.0-only
// The names and the pictures that people chose: a name passes for nothing else on the page,
// and a picture comes only when the operator asks for it.
import { type ComponentChildren, render } from "preact";
import { act } from "preact/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import { Nickname, People, Picture } from "../src/people.tsx";
import {
  COMMON_TEXT as C,
  FILE_TEXT as F,
  MEDIA_TEXT as M,
  NOTICES,
  REPORT_TEXT as R,
} from "../src/strings.ts";
import { called, dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const URI = "mxc://hs2.usir.test/Face";
const FILE = "/_usir/admin/v1/media/hs2.usir.test/Face";
const VIEW = `${FILE}/view`;
const REPORT = `r_${"a".repeat(22)}`;
const NOT_HELD = { errcode: "USIR_GOVERNANCE_MEDIA_NOT_HELD", error: "for developers only" };
const GIF = Uint8Array.from("GIF89a\x01\x00\x01\x00\x80\x00\x00", (char) => char.charCodeAt(0));

let root: HTMLElement;
let page: ReturnType<typeof dom>;
let server: FakeServer;
let revoked: string[];

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
  page = dom(root);
  server = new FakeServer();
  revoked = [];
  vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:https://hs1.usir.test/1");
  vi.spyOn(URL, "revokeObjectURL").mockImplementation((url) => {
    revoked.push(url);
  });
});

afterEach(() => {
  act(() => render(null, root)); // with the clean-up, or it falls into the next test
  root.remove();
  vi.restoreAllMocks();
});

const draw = (what: ComponentChildren) => act(() => render(what, root));
const props = (ended = () => {}) => ({ api: new AdminApi(server.fetch), onSessionEnded: ended });

describe("a name", () => {
  it("stands in a box of its own, with what it hides spelled out", () => {
    draw(
      <p>
        @mallory:hs2.usir.test <Nickname name={"<b>小红</b>\u202E · 本服务器核对的"} />
      </p>,
    );
    const box = root.querySelector(".nickname");
    expect(box?.textContent).toBe("<b>小红</b>[U+202E] · 本服务器核对的");
    expect(root.querySelector("p")?.lastElementChild).toBe(box);
    expect(root.querySelector("b")).toBeNull();
  });

  it("is cut where there is no room for all of it", () => {
    draw(<Nickname name={"长".repeat(256)} />);
    expect(root.textContent).toBe("长".repeat(256));
    draw(<Nickname name={"长".repeat(256)} most={80} />);
    expect(root.textContent).toBe(`${"长".repeat(80)}…`);
  });
});

describe("a picture", () => {
  it("comes only when the operator asks, at once then, and goes when they close it", async () => {
    server.answer("POST", VIEW, 200, GIF);
    draw(<Picture uri={URI} {...props()} />);
    expect(page.buttons()).toEqual([F.showPicture]);
    expect(server.calls).toEqual([]);

    page.click(page.button(F.showPicture));
    expect(root.textContent).toContain(F.loading);
    expect(root.textContent).toContain(F.pictureHint);
    expect(await called(server, "POST", VIEW)).toEqual({ v: 1 });
    await page.shows(F.close);
    expect(root.querySelector("img")?.getAttribute("src")).toBe("blob:https://hs1.usir.test/1");
    // Nothing is known of when a report came in: it says nothing about that.
    expect(root.textContent).not.toContain(F.notKept);

    page.click(page.button(F.close));
    expect(page.buttons()).toEqual([F.showPicture]);
    expect(root.querySelector("img")).toBeNull();
    expect(revoked).toEqual(["blob:https://hs1.usir.test/1"]);
    expect(server.calls).toHaveLength(1);
  });

  it("can be quarantined and deleted once it is open", async () => {
    server.answer("POST", VIEW, 200, GIF);
    server.answer("POST", `${FILE}/quarantine`, 200, { v: 1 });
    draw(<Picture uri={URI} {...props()} />);
    page.click(page.button(F.showPicture));
    await page.shows(F.close);
    expect(page.buttons()).toEqual([F.close, M.quarantine, M.unquarantine, M.delete]);
    page.click(page.button(M.quarantine));
    page.submit(root.querySelector("form"));
    await page.shows(M.quarantined);
  });

  it("is only looked at where its file is another server's business", async () => {
    server.answer("POST", VIEW, 404, NOT_HELD);
    draw(<Picture uri={URI} act={false} {...props()} />);
    page.click(page.button(F.showPicture));
    await page.shows(F.notHeld("hs2.usir.test"));
    expect(page.buttons()).toEqual([F.fetch("hs2.usir.test"), C.cancel]);

    server.answer("POST", VIEW, 200, GIF);
    page.click(page.button(F.fetch("hs2.usir.test")));
    await page.shows(F.close);
    expect(server.calls.at(-1)?.body).toEqual({ v: 1, fetch: true });
    expect(root.textContent).toContain(F.unchecked);
    expect(page.buttons()).toEqual([F.close]);
  });

  it("that did not come can be asked for again", async () => {
    server.failNetwork("POST", VIEW);
    draw(<Picture uri={URI} {...props()} />);
    page.click(page.button(F.showPicture));
    await page.shows(NOTICES.network);
    server.answer("POST", VIEW, 200, GIF);
    page.click(page.button(F.show));
    await page.shows(F.close);
    expect(root.textContent).not.toContain(NOTICES.network);
  });

  it("ends with the session", async () => {
    const ended = vi.fn();
    server.answer("POST", VIEW, 401, { errcode: "M_UNKNOWN_TOKEN" });
    draw(<Picture uri={URI} {...props(ended)} />);
    page.click(page.button(F.showPicture));
    await vi.waitFor(() => expect(ended).toHaveBeenCalledTimes(1));
  });

  it("that is no file of a server is not opened", () => {
    draw(<Picture uri="https://evil.example/pixel.png" {...props()} />);
    expect(root.textContent).toBe(F.badAddress);
    expect(page.buttons()).toEqual([]);
  });
});

describe("the people in a report", () => {
  it("are listed with the names and the pictures they have, each next to the ID", async () => {
    draw(
      <People
        people={[
          { user_id: "@bob:hs1.usir.test", name: "小明", avatar: "mxc://hs1.usir.test/Bob" },
          { user_id: "@carol:hs2.usir.test", name: "@bob:hs1.usir.test" },
          { user_id: "@mallory:hs2.usir.test", avatar: URI },
        ]}
        reportId={REPORT}
        {...props()}
      />,
    );
    expect(root.textContent?.startsWith(R.people)).toBe(true);
    expect(root.textContent).not.toContain(R.backThenHint);
    const rows = [...root.querySelectorAll("li")];
    expect(rows.map((row) => row.querySelector(".nickname")?.textContent)).toEqual([
      "小明",
      "@bob:hs1.usir.test",
      undefined,
    ]);
    expect(rows.map((row) => row.querySelector(".ids")?.textContent)).toEqual([
      "@bob:hs1.usir.test",
      "@carol:hs2.usir.test",
      "@mallory:hs2.usir.test",
    ]);
    expect(rows.map((row) => page.buttons(row))).toEqual([[F.showPicture], [], [F.showPicture]]);

    server.answer("POST", VIEW, 200, GIF);
    page.click(page.button(F.showPicture, rows[2]));
    expect(await called(server, "POST", VIEW)).toEqual({ v: 1 });
    expect(server.calls).toHaveLength(1);
  });

  it("are also shown as they were, with the picture that the report keeps", async () => {
    draw(
      <People
        people={[
          {
            user_id: "@mallory:hs2.usir.test",
            name: "路人",
            avatar: "mxc://hs2.usir.test/Now",
            before: [{ name: "小王" }, { name: "官方客服", avatar: URI }, { avatar: URI }],
          },
          { user_id: "@carol:hs2.usir.test", before: [{ name: "退款专员" }] },
        ]}
        reportId={REPORT}
        {...props()}
      />,
    );
    const rows = [...root.querySelectorAll("li")];
    expect(rows.map((row) => row.querySelector("span")?.textContent)).toEqual([
      "路人 @mallory:hs2.usir.test",
      `${R.backThen}小王`,
      `${R.backThen}官方客服`,
      R.backThen,
      "@carol:hs2.usir.test",
      `${R.backThen}退款专员`,
    ]);
    expect(rows.map((row) => page.buttons(row).length)).toEqual([1, 0, 1, 1, 0, 0]);
    expect(root.textContent).toContain(R.backThenHint);

    server.answer("POST", VIEW, 200, GIF, { "Usir-Kept-For-Report": REPORT });
    page.click(page.button(F.showPicture, rows[2]));
    expect(await called(server, "POST", VIEW)).toEqual({ v: 1, report_id: REPORT });
    await page.shows(F.kept);
  });
});
