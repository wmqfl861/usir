// SPDX-License-Identifier: AGPL-3.0-only
// What the parts of the server's condition share (condition.tsx, connections.tsx): what to do
// about one that needs the operator, and how something goes that has failed.

import type { ComponentChildren } from "preact";
import type { Failure } from "./governance.ts";
import { CODES_TEXT as C, formatTime, sentences, CONDITION_TEXT as T } from "./strings.ts";

/** What to do, which takes a command on the server itself. */
export function Steps({
  run,
  command,
  hint,
  children,
}: {
  run: string;
  command: string;
  hint?: string;
  children?: ComponentChildren;
}) {
  return (
    <details class="steps">
      <summary>{T.how}</summary>
      <p>{run}</p>
      <pre>{command}</pre>
      {children}
      {hint !== undefined && <p>{hint}</p>}
    </details>
  );
}

/** What to say about each step that failed, given how. */
export type StepTexts = Readonly<Record<string, (detail: string) => string>>;

/** Since when none have gone well, and what became of the last one. */
export function failing(some: { failure?: Failure } | undefined, steps: StepTexts): string {
  if (some?.failure === undefined) {
    return "";
  }
  const { step, detail, since_ts, count } = some.failure;
  const said = steps[step]?.(detail) ?? `${step} (${detail})`;
  return sentences(C.failure(formatTime(since_ts), count), said);
}
