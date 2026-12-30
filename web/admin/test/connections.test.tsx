// SPDX-License-Identifier: AGPL-3.0-only
// What the first page says about other servers, the relay and the community directory, and the
// button that has the server try again those that something waits for. How the page reads all
// this, and once more after a try, is in overview-page.test.tsx.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import { ConditionNotice } from "../src/condition.tsx";
import { ConnectionsSection, TryAgain } from "../src/connections.tsx";
import type { ServerCondition } from "../src/governance.ts";
import {
  CONDITION_TEXT,
  formatTime,
  NOTICES,
  PAGES,
  CONNECTIONS_TEXT as T,
} from "../src/strings.ts";
import { dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const HOUR = 60 * 60 * 1000;
const NOW = Date.UTC(2026, 11, 30, 2);
const DIRECTORY = "directory.example.org";
const RETRY = "/_usir/admin/v1/waiting_servers/retry";

let root: HTMLElement;
let page: ReturnType<typeof dom>;

beforeEach(() => {
  root = document.createElement("div");
  document.body.append(root);
  page = dom(root);
});

afterEach(() => {
  render(null, root);
  root.remove();
  vi.useRealTimers();
});

const texts = (found?: Element | null) =>
  [...(found?.querySelectorAll(":scope > ul > li, details li") ?? [])].map((li) => li.textContent);
const commands = (found?: Element | null) =>
  [...(found?.querySelectorAll("pre") ?? [])].map((pre) => pre.textContent);
const waits = (server_name: string, hours: number) => ({
  server_name,
  since_ts: NOW - hours * HOUR,
  next_ts: NOW + hours * HOUR,
});
const failure = (step: string, detail: string, count = 30) => ({
  failure: { step, detail, since_ts: NOW - count * HOUR, last_ts: NOW, count },
});
/** The beginning of what is said about a ``failure``. */
const since = (count = 30) => `从 ${formatTime(NOW - count * HOUR)} 起，连着 ${count} 次都没有成。`;

/** Both parts of the page, with a button that does nothing. */
function show(answer: Omit<ServerCondition, "v">): void {
  const read = { value: { v: 1 as const, ...answer } };
  const retry = <button type="button">{T.retry}</button>;
  render(
    <>
      <ConditionNotice read={read} retry={retry} />
      <ConnectionsSection read={read} retry={retry} />
    </>,
    root,
  );
}
const section = () => root.querySelector("section.connections");
const line = (name: string) => section()?.querySelector(`[data-connection="${name}"]`);
const need = (name: string) => root.querySelector(`[data-need="${name}"]`);

describe("the connections", () => {
  it("are said to be well while they are", () => {
    show({
      needs: [],
      servers: { arrived_ts: NOW - HOUR, waiting: [], more: 0 },
      relay: { worked_ts: NOW },
      directory: { host: DIRECTORY, ours: false, worked_ts: NOW - 2 * HOUR },
    });
    expect(texts(section())).toEqual([
      `别的服务器：没有连不上的。最近送到的一条是 ${formatTime(NOW - HOUR)} 写的。`,
      `中继：最近一次答话是 ${formatTime(NOW)}。`,
      `社群目录 ${DIRECTORY}：最近一次答话是 ${formatTime(NOW - 2 * HOUR)}。`,
    ]);
    expect(section()?.querySelector(".hint")?.textContent).toBe(T.hint);
    expect(page.buttons()).toEqual([]);
    expect(root.querySelector(".notice")).toBeNull();
  });

  it("say what is not known yet", () => {
    show({
      needs: [],
      servers: { waiting: [], more: 0 },
      relay: {},
      directory: { host: DIRECTORY, ours: true },
    });
    expect(texts(section())).toEqual([
      "别的服务器：没有连不上的。",
      `中继：${T.relayUntried}`,
      `社群目录 ${DIRECTORY}：${T.directoryUntried}`,
    ]);
  });

  it("have a line only for what the server sends, and are not there without any", () => {
    show({ needs: [], directory: { host: DIRECTORY, ours: false } });
    expect(texts(section())).toHaveLength(1);
    show({ needs: [], mail: { refused: 0 } });
    expect(section()).toBeNull();
  });

  it("name the servers that something waits for", () => {
    show({
      needs: [],
      servers: {
        arrived_ts: NOW,
        waiting: [waits("chat.example.org", 2), waits("old.example.net", 90)],
        more: 0,
      },
    });
    const about = line("servers");
    expect(about?.textContent).toContain(
      `别的服务器：有 2 台连不上，发给它们的在这里等着。最近送到的一条是 ${formatTime(NOW)} 写的。`,
    );
    expect(texts(about)).toEqual([
      T.server("chat.example.org", formatTime(NOW - 2 * HOUR), formatTime(NOW + 2 * HOUR)),
      T.server("old.example.net", formatTime(NOW - 90 * HOUR), formatTime(NOW + 90 * HOUR)),
    ]);
    expect(page.buttons(about ?? root)).toEqual([T.retry]);
    expect(root.querySelector(".notice")).toBeNull();
  });
});

describe("what needs the operator", () => {
  it("is that nothing arrives at any other server", () => {
    show({
      needs: ["servers_failing"],
      servers: {
        arrived_ts: NOW - 30 * HOUR,
        waiting: [waits("a.example.org", 28), waits("b.example.org", 30)],
        more: 5,
      },
    });
    const about = need("servers_failing");
    expect(root.firstElementChild?.contains(about)).toBe(true);
    expect(about?.textContent).toContain(
      `${T.serversFailing} 有 7 台连不上，发给它们的在这里等着。` +
        `最近送到的一条是 ${formatTime(NOW - 30 * HOUR)} 写的。${T.serversFailingWhy}`,
    );
    expect(texts(about)).toHaveLength(3);
    expect(texts(about)[2]).toBe("还有 5 台。");
    expect(commands(about)).toEqual([T.command]);
    // The page is called so in the menu.
    const blocked = PAGES.find(({ path }) => path === "servers");
    expect(T.serversHint).toContain(`“${blocked?.title}”页`);
    // The button stands beside the sentence that leads to it, and further down once more.
    expect(about?.textContent).toContain(`${T.serversAgain}${T.retry}`);
    expect(page.buttons()).toEqual([T.retry, T.retry]);
  });

  it("is that nothing has ever arrived", () => {
    const waiting = ["a", "b", "c"].map((name) => waits(`${name}.example.org`, 25));
    show({ needs: ["servers_failing"], servers: { waiting, more: 0 } });
    expect(need("servers_failing")?.textContent).toContain(
      "有 3 台连不上，发给它们的在这里等着。还没有送到过一条。",
    );
  });

  it("is that the relay does not answer", () => {
    show({ needs: ["relay_failing"], relay: failure("connect", "TimeoutError") });
    const about = need("relay_failing");
    const how = `${since()}它不答话（TimeoutError）。`;
    expect(about?.textContent).toContain(`${T.relayFailing} ${how}${T.relayWhy}`);
    expect(commands(about)).toEqual([T.command, T.relayCommand]);
    expect(texts(section())).toEqual([T.relay(how)]);
  });

  it("is that the traffic of the relay is not counted", () => {
    show({ needs: ["relay_failing"], relay: failure("reports", "ConnectionRefusedError") });
    const about = need("relay_failing");
    expect(about?.textContent).toContain(
      `${T.relayUncounted} ${since()}它照常在用，可是转发了多少流量没有报上来` +
        `（ConnectionRefusedError），每个账号每天的上限不起作用。${T.relayUncountedWhy}`,
    );
    expect(about?.textContent).not.toContain(T.relayWhy);
    expect(commands(about)).toEqual([T.command, T.relayCommand]);
  });

  it.each([
    ["connect", "TimeoutError", "连不上那里（TimeoutError）。", "cutOff"],
    ["message", "HTTP 403", "那里回答的不是目录的内容（HTTP 403）。", "cutOff"],
    ["message", "HTTP 502", "那里回答的不是目录的内容（HTTP 502）。", "behind"],
  ] as const)("is that the directory does not answer: %s, %s", (step, detail, says, advice) => {
    const directory = { host: DIRECTORY, ours: false, ...failure(step, detail) };
    show({ needs: ["directory_failing"], directory });
    const about = need("directory_failing");
    const { cutOff, behind, again } = CONDITION_TEXT;
    expect(about?.textContent).toContain(
      `${T.directoryFailing} ${since()}${says}${T.directoryWhy}` +
        `${advice === "behind" ? behind : cutOff(DIRECTORY)}${again}`,
    );
    expect(commands(about)).toEqual([T.directoryOffCommand]);
    expect(texts(section())).toEqual([T.directory(DIRECTORY, `${since()}${says}`)]);
  });

  it("is a directory on the server itself, whose log says more", () => {
    const directory = { host: DIRECTORY, ours: true, ...failure("message", "HTTP 502", 3) };
    show({ needs: ["directory_failing"], directory });
    const about = need("directory_failing");
    expect(about?.textContent).toContain(T.directoryOurs);
    expect(about?.textContent).not.toContain(CONDITION_TEXT.behind);
    expect(commands(about)).toEqual([T.command, T.directoryLogCommand]);
  });
});

describe("the button that has the server try again", () => {
  function button(server: FakeServer) {
    const calls = { onTried: vi.fn(), onSessionEnded: vi.fn() };
    render(<TryAgain api={new AdminApi(server.fetch)} {...calls} />, root);
    return calls;
  }

  it("says how many are tried, and has the page look again after a while", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const server = new FakeServer();
    server.answer("POST", RETRY, 200, { v: 1, tried: 7 });
    const { onTried } = button(server);
    expect(root.textContent).toBe(T.retry);

    page.click(page.button(T.retry));
    // One try at a time.
    expect(page.button(T.retry).disabled).toBe(true);
    await page.shows("正在再连 7 台。");
    expect(page.button(T.retry).disabled).toBe(false);
    expect(server.callsTo("POST", RETRY)).toHaveLength(1);
    expect(server.callsTo("POST", RETRY)[0]?.body).toEqual({ v: 1 });

    expect(onTried).not.toHaveBeenCalled();
    vi.advanceTimersByTime(5000);
    expect(onTried).toHaveBeenCalledOnce();
  });

  it("says so where the server is trying all of them already", async () => {
    const server = new FakeServer();
    server.answer("POST", RETRY, 200, { v: 1, tried: 0 });
    button(server);
    page.click(page.button(T.retry));
    await page.shows("它们都已经在连了。");
  });

  it("says when it could not ask, and can be pressed again", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const server = new FakeServer();
    server.failNetwork("POST", RETRY);
    const { onTried, onSessionEnded } = button(server);
    page.click(page.button(T.retry));
    await page.shows(NOTICES.network);
    vi.advanceTimersByTime(60_000);
    expect(onTried).not.toHaveBeenCalled();

    server.answer("POST", RETRY, 200, { v: 1, tried: 1 });
    page.click(page.button(T.retry));
    await page.shows("正在再连 1 台。");
    expect(root.textContent).not.toContain(NOTICES.network);
    expect(onSessionEnded).not.toHaveBeenCalled();
  });

  it("does not look any more once the page is left", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const server = new FakeServer();
    server.answer("POST", RETRY, 200, { v: 1, tried: 7 });
    const { onTried } = button(server);
    page.click(page.button(T.retry));
    await page.shows("正在再连 7 台。");
    render(null, root);
    vi.advanceTimersByTime(60_000);
    expect(onTried).not.toHaveBeenCalled();
  });

  it("leaves the page once the session is over", async () => {
    const server = new FakeServer();
    server.answer("POST", RETRY, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    const { onSessionEnded } = button(server);
    page.click(page.button(T.retry));
    await vi.waitFor(() => expect(onSessionEnded).toHaveBeenCalledOnce());
  });
});
