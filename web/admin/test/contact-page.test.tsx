// SPDX-License-Identifier: AGPL-3.0-only
// The page on how users reach the operator against a stand-in admin API: what is there, saving
// and removing it, what does not fit, and a failure; and the same on the overview.
import { render } from "preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminApi } from "../src/api.ts";
import type { Contact } from "../src/contact.ts";
import { ContactPage, ContactSection } from "../src/contact-page.tsx";
import {
  COMMON_TEXT as C,
  NOTICES,
  OVERVIEW_TEXT as O,
  CONTACT_TEXT as T,
} from "../src/strings.ts";
import type { Read } from "../src/ui.tsx";
import { called, dom } from "./dom.ts";
import { FakeServer } from "./fake.ts";

const PATH = "/_usir/admin/v1/contact";
const BOTH: Contact = { v: 1, email: "help@example.org", page: "https://example.org/help" };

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
});

function show(server: FakeServer, onSessionEnded: () => void = () => {}) {
  render(<ContactPage api={new AdminApi(server.fetch)} onSessionEnded={onSessionEnded} />, root);
}

const field = (name: string) => root.querySelector<HTMLInputElement>(`input[name="${name}"]`);

/** The form, once what is there has been read. */
async function form(): Promise<HTMLFormElement> {
  await vi.waitFor(() => expect(root.querySelector("form")).not.toBeNull());
  return root.querySelector("form") as HTMLFormElement;
}

const save = () => page.submit(root.querySelector("form"));

describe("the page on how users reach the operator", () => {
  it("shows what is there, and says that it is public", async () => {
    const server = new FakeServer();
    server.answer("GET", PATH, 200, BOTH);
    show(server);

    await form();
    expect(field("email")?.value).toBe(BOTH.email);
    expect(field("page")?.value).toBe(BOTH.page);
    expect(root.textContent).toContain(T.hint);
    expect(root.textContent).toContain(T.isPublic);
  });

  it("saves both, and shows them as the server has them now", async () => {
    const server = new FakeServer();
    server.answer("GET", PATH, 200, { v: 1 });
    server.answer("PUT", PATH, 200, BOTH);
    show(server);

    await form();
    page.type(field("email"), " help@example.org ");
    page.type(field("page"), "example.org/help");
    save();
    expect(await called(server, "PUT", PATH)).toEqual(BOTH);
    await page.shows(T.saved);
    expect(field("email")?.value).toBe(BOTH.email);
    expect(field("page")?.value).toBe(BOTH.page);

    // What was saved is not what the fields say any more.
    page.type(field("page"), "https://example.org/other");
    expect(root.textContent).not.toContain(T.saved);
  });

  it("leaves out an empty field, and says that nothing is left when both are", async () => {
    const server = new FakeServer();
    server.answer("GET", PATH, 200, BOTH);
    server.queue(
      "PUT",
      PATH,
      { status: 200, body: { v: 1, email: BOTH.email } },
      { status: 200, body: { v: 1 } },
    );
    show(server);

    await form();
    page.type(field("page"), "  ");
    save();
    expect(await called(server, "PUT", PATH)).toEqual({ v: 1, email: BOTH.email });
    await page.shows(T.saved);

    page.type(field("email"), "");
    save();
    expect(await called(server, "PUT", PATH, 2)).toEqual({ v: 1 });
    await page.shows(T.removed);
  });

  it("sends nothing that does not fit, and says so at that field", async () => {
    const server = new FakeServer();
    server.answer("GET", PATH, 200, { v: 1 });
    show(server);

    await form();
    page.type(field("email"), "help");
    save();
    await page.shows(T.problems.email);
    expect(field("email")?.getAttribute("aria-invalid")).toBe("true");
    expect(field("page")?.getAttribute("aria-invalid")).toBe("false");
    // Whoever changes the field reads the notice no more.
    page.type(field("email"), "help@example.org");
    expect(root.textContent).not.toContain(T.problems.email);

    page.type(field("page"), "http://example.org/");
    save();
    await page.shows(T.problems.page);
    expect(server.callsTo("PUT", PATH)).toHaveLength(0);
  });

  it("keeps what was typed when the server cannot be reached", async () => {
    const server = new FakeServer();
    server.answer("GET", PATH, 200, { v: 1 });
    server.failNetwork("PUT", PATH);
    show(server);

    await form();
    page.type(field("email"), "help@example.org");
    save();
    await page.shows(NOTICES.network);
    expect(field("email")?.value).toBe("help@example.org");
    expect(root.textContent).not.toContain(T.saved);

    server.answer("PUT", PATH, 200, { v: 1, email: "help@example.org" });
    const answer = server.hold("PUT", PATH);
    expect(page.button(T.save).disabled).toBe(false);
    save();
    expect(page.button(T.save).disabled).toBe(true);
    expect(root.textContent).not.toContain(NOTICES.network);
    answer();
    await page.shows(T.saved);
    expect(page.button(T.save).disabled).toBe(false);
  });

  it("offers no form while it cannot tell what is there, and reads it again", async () => {
    const server = new FakeServer();
    server.answer("GET", PATH, 500, { errcode: "M_UNKNOWN" });
    show(server);

    await page.shows(O.unavailable);
    expect(root.querySelector("form")).toBeNull();
    server.answer("GET", PATH, 200, BOTH);
    page.click(page.button(C.reload));
    await form();
    expect(field("email")?.value).toBe(BOTH.email);
  });

  it("leaves the page when the session has ended", async () => {
    const server = new FakeServer();
    server.answer("GET", PATH, 200, { v: 1 });
    server.answer("PUT", PATH, 401, { errcode: "USIR_ADMIN_SESSION_INVALID" });
    const ended = vi.fn();
    show(server, ended);

    await form();
    page.type(field("email"), "help@example.org");
    save();
    await vi.waitFor(() => expect(ended).toHaveBeenCalledOnce());
  });
});

describe("the contact on the overview", () => {
  function section(read: Read<Contact>): void {
    render(
      <ContactSection read={read} open={(label) => <a href="/admin/contact">{label}</a>} />,
      root,
    );
  }

  it("names what is there now, as text", () => {
    const { email, page } = BOTH as Required<Contact>;
    for (const [contact, lines] of [
      [BOTH, [T.atEmail(email), T.atPage(page)]],
      [{ v: 1, email }, [T.atEmail(email)]],
      [{ v: 1, page }, [T.atPage(page)]],
    ] as const) {
      section({ value: contact });
      // The link to the page of the console is the only one.
      expect([...root.querySelectorAll("a")].map((a) => a.textContent)).toEqual([T.change]);
      const paragraphs = [...root.querySelectorAll("p")].map((p) => p.textContent);
      expect(paragraphs).toEqual([...lines, T.change]);
    }
  });

  it("says when nothing is, and when that cannot be told", () => {
    section({ value: { v: 1 } });
    expect(root.textContent).toBe(T.title + T.none + T.write);

    section(null);
    expect(root.textContent).toBe(T.title + C.loading + T.change);
    section({ failed: true });
    expect(root.textContent).toBe(T.title + O.unavailable + T.change);
  });
});
