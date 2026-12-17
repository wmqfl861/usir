// SPDX-License-Identifier: AGPL-3.0-only
// What the page tests do with a rendered page: wait for a text, find buttons and entries,
// click, type and submit as a person would, one render at a time.

import { act } from "preact/test-utils";
import { expect, vi } from "vitest";
import type { FakeServer } from "./fake.ts";

export function dom(root: HTMLElement) {
  const shows = async (text: string): Promise<void> => {
    await vi.waitFor(() => expect(root.textContent).toContain(text));
  };

  /** The button with exactly this text, in ``within`` (the whole page by default). */
  const button = (text: string, within: ParentNode = root): HTMLButtonElement => {
    const found = [...within.querySelectorAll("button")].find((b) => b.textContent === text);
    if (found === undefined) {
      throw new Error(`no button ${text}`);
    }
    return found;
  };

  const buttons = (within: ParentNode = root): string[] =>
    [...within.querySelectorAll("button")].map((b) => b.textContent ?? "");

  /** The entries on the page (accounts, communities, files, servers), in order. */
  const entries = (): HTMLElement[] => [...root.querySelectorAll<HTMLElement>("article.entry")];

  const click = (element: HTMLElement | null | undefined): void => {
    act(() => {
      element?.click();
    });
  };

  const type = (field: Element | null | undefined, value: string): void => {
    const input = field as HTMLInputElement | HTMLTextAreaElement;
    act(() => {
      input.value = value;
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
  };

  const choose = (select: Element | null | undefined, value: string): void => {
    const field = select as HTMLSelectElement;
    act(() => {
      field.value = value;
      field.dispatchEvent(new Event("change", { bubbles: true }));
    });
  };

  /** Submits a form as its submit button would, also when the button is disabled. */
  const submit = (form: Element | null | undefined): void => {
    act(() => {
      form?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    });
  };

  return { shows, button, buttons, entries, click, type, choose, submit };
}

/** Waits for the ``times``-th call to a method and URL, and gives its body. */
export async function called(server: FakeServer, method: string, url: string, times = 1) {
  await vi.waitFor(() => expect(server.callsTo(method, url)).toHaveLength(times));
  return server.callsTo(method, url).at(-1)?.body;
}

/** Overrides of test data, where undefined leaves a field out. */
export type Overrides<T> = { [K in keyof T]?: T[K] | undefined };

/** ``value`` without its undefined fields, as an answer of the module has none. */
export function defined<T extends object>(value: Overrides<T>): T {
  return Object.fromEntries(Object.entries(value).filter(([, v]) => v !== undefined)) as T;
}
