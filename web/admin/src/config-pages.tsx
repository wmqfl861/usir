// SPDX-License-Identifier: AGPL-3.0-only
// The tunables (admin-auth.yaml, WP1): all of them on the settings page, grouped by
// sub-package, and the self-hosted server's pages of retention and storage, which show a
// few of them. Edits stay in the page until they are saved together; the module takes
// them all or none, and they take effect at once, but for keeping something for less time:
// that deletes what is older, so it counts only days later, and the page says from when.

import { useEffect, useState } from "preact/hooks";
import type { AdminApi } from "./api.ts";
import {
  bytesOf,
  type Config,
  deletesLater,
  type Problem,
  parseValue,
  RETENTION_KEYS,
  SIZE_UNITS,
  STORAGE_KEYS,
  setValue,
  sizeDraft,
  type Tunable,
  type TunableValue,
  unitOf,
} from "./config.ts";
import {
  COMMON_TEXT as C,
  CONFIG_GROUPS,
  configNotice,
  formatSize,
  formatTime,
  ONE_UNIT,
  CONFIG_TEXT as T,
  TUNABLE_LABELS,
  UNIT_LABELS,
} from "./strings.ts";
import { Failure, useFailure } from "./ui.tsx";

export interface ConfigPageProps {
  api: AdminApi;
  onSessionEnded: () => void;
}

type Draft = string | boolean;

/** A value as the page writes it: sizes in B to TB, periods with their unit. */
export function formatValue(key: string, value: TunableValue): string {
  if (typeof value === "boolean") {
    return value ? T.on : T.off;
  }
  if (typeof value === "string") {
    return value;
  }
  const unit = unitOf(key);
  if (unit === "bytes") {
    return formatSize(value);
  }
  return `${value}${unit === null ? "" : (value === 1 ? ONE_UNIT : UNIT_LABELS)[unit]}`;
}

export function SettingsPage(props: ConfigPageProps) {
  return <ConfigEditor {...props} intro={T.settingsIntro} grouped={true} />;
}

export function RetentionPage(props: ConfigPageProps) {
  return <ConfigEditor {...props} intro={T.retentionIntro} keys={RETENTION_KEYS} />;
}

export function StoragePage(props: ConfigPageProps) {
  return <ConfigEditor {...props} intro={T.storageIntro} keys={STORAGE_KEYS} />;
}

/** What the page sends parseValue: sizes are typed with a unit. */
function typedFor(key: string, draft: Draft): Draft {
  return unitOf(key) === "bytes" && typeof draft === "string" ? bytesOf(draft) : draft;
}

/** The draft that puts a tunable back to ``value``, as its field shows it. */
function draftOf(key: string, value: TunableValue): Draft {
  if (typeof value === "boolean") {
    return value;
  }
  return unitOf(key) === "bytes" && typeof value === "number" ? sizeDraft(value) : String(value);
}

/**
 * The tunables named by ``keys``, in that order and as far as this server has them, or
 * all of them, grouped by sub-package.
 */
export function ConfigEditor({
  api,
  onSessionEnded,
  keys,
  intro,
  grouped = false,
}: ConfigPageProps & { keys?: readonly string[]; intro?: string; grouped?: boolean }) {
  const [config, setConfig] = useState<Config | null>(null);
  const [drafts, setDrafts] = useState<Record<string, Draft>>({});
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const { failure, fail, clear } = useFailure(onSessionEnded, configNotice);

  useEffect(() => {
    let cancelled = false;
    setConfig(null);
    setSaved(null);
    clear();
    api.call<Config>("GET", "/config").then(
      (answer) => {
        if (!cancelled) {
          setConfig(answer);
          setDrafts({});
        }
      },
      (error: unknown) => {
        if (!cancelled) {
          fail(error);
        }
      },
    );
    return () => {
      cancelled = true;
    };
  }, [api, round]);

  const head = intro === undefined ? null : <p class="hint">{intro}</p>;
  if (config === null) {
    return (
      <>
        {head}
        <Failure text={failure} />
        {failure === null && <p class="state">{C.loading}</p>}
        {failure !== null && (
          <p class="actions">
            <button type="button" onClick={() => setRound(round + 1)}>
              {C.reload}
            </button>
          </p>
        )}
      </>
    );
  }

  const changes: Record<string, TunableValue> = {};
  const problems: Record<string, Problem> = {};
  for (const [key, draft] of Object.entries(drafts)) {
    const tunable = config.values[key];
    if (tunable === undefined) {
      continue;
    }
    const parsed = parseValue(tunable, typedFor(key, draft));
    if ("problem" in parsed) {
      problems[key] = parsed.problem;
    } else if (parsed.value !== setValue(tunable)) {
      changes[key] = parsed.value;
    }
  }
  const changeCount = Object.keys(changes).length;
  const problemCount = Object.keys(problems).length;
  const lowered = Object.entries(changes).filter(([key, value]) => {
    const tunable = config.values[key];
    return tunable !== undefined && deletesLater(tunable, value);
  }).length;

  const edit = (key: string, draft: Draft) => {
    setSaved(null);
    setDrafts((current) => ({ ...current, [key]: draft }));
  };
  const undo = (key: string) =>
    setDrafts((current) => Object.fromEntries(Object.entries(current).filter(([k]) => k !== key)));

  const save = async () => {
    clear();
    setSaved(null);
    if (changeCount === 0 || problemCount > 0) {
      return;
    }
    setBusy(true);
    try {
      const answer = await api.call<Config>("PATCH", "/config", { v: 1, values: changes });
      setConfig(answer);
      setDrafts({});
      const later = Object.keys(changes).some(
        (key) => answer.values[key]?.next_value !== undefined,
      );
      setSaved(later ? T.savedForLater : T.saved);
    } catch (error) {
      fail(error);
    } finally {
      setBusy(false);
    }
  };

  const shown =
    keys === undefined
      ? Object.keys(config.values).sort()
      : keys.filter((key) => config.values[key] !== undefined);

  const row = (key: string) => {
    const tunable = config.values[key];
    if (tunable === undefined) {
      return null;
    }
    const draft = drafts[key];
    const problem = problems[key];
    const chosen = changes[key] ?? setValue(tunable);
    return (
      <li key={key} class={key in changes ? "tunable changed" : "tunable"} data-key={key}>
        <Field name={key} tunable={tunable} draft={draft} onEdit={(next) => edit(key, next)} />
        <p class="hint">
          {key in changes && <strong>{`${T.changed} · `}</strong>}
          {hintOf(key, tunable)}
        </p>
        {!(key in changes) && tunable.next_value !== undefined && (
          <p class="waiting">
            {T.waiting(
              formatValue(key, tunable.next_value),
              formatTime(tunable.next_from_ts ?? 0),
              formatValue(key, tunable.value),
            )}
          </p>
        )}
        {key in changes && deletesLater(tunable, chosen) && (
          <p class="waiting">{T.lowering(tunable.lower_after_days ?? 0)}</p>
        )}
        {problem !== undefined && (
          <p class="notice" role="alert">
            {problemText(key, tunable, problem)}
          </p>
        )}
        {(draft !== undefined ||
          tunable.next_value !== undefined ||
          (problem === undefined && chosen !== tunable.default)) && (
          <p class="actions">
            {draft !== undefined && (
              <button type="button" onClick={() => undo(key)}>
                {T.undo}
              </button>
            )}
            {draft === undefined && tunable.next_value !== undefined && (
              <button type="button" onClick={() => edit(key, draftOf(key, tunable.value))}>
                {T.takeBack(formatValue(key, tunable.value))}
              </button>
            )}
            {problem === undefined && chosen !== tunable.default && (
              <button type="button" onClick={() => edit(key, draftOf(key, tunable.default))}>
                {T.toDefault}
              </button>
            )}
          </p>
        )}
      </li>
    );
  };

  const groups = new Map<string, string[]>();
  for (const key of shown) {
    const prefix = grouped ? (key.split(".", 1)[0] ?? key) : "";
    groups.set(prefix, [...(groups.get(prefix) ?? []), key]);
  }

  return (
    <>
      {head}
      {shown.length === 0 && <p>{T.missing}</p>}
      {[...groups].map(([prefix, inGroup]) => (
        <section key={prefix} class="tunables">
          {grouped && <h3>{CONFIG_GROUPS[prefix] ?? prefix}</h3>}
          <ul>{inGroup.map(row)}</ul>
        </section>
      ))}
      <div class="save-bar">
        <Failure text={failure} />
        {problemCount > 0 && <p class="hint">{T.fixFirst}</p>}
        {lowered > 0 && <p class="hint">{T.loweringCount(lowered)}</p>}
        {saved !== null && <p class="done">{saved}</p>}
        <p class="actions">
          <button
            type="button"
            disabled={busy || changeCount === 0 || problemCount > 0}
            onClick={save}
          >
            {changeCount === 0 ? T.save : T.saveCount(changeCount)}
          </button>
          <button
            type="button"
            disabled={busy || Object.keys(drafts).length === 0}
            onClick={() => {
              setDrafts({});
              setSaved(null);
            }}
          >
            {T.discard}
          </button>
          <button type="button" disabled={busy} onClick={() => setRound(round + 1)}>
            {C.reload}
          </button>
        </p>
      </div>
    </>
  );
}

function hintOf(key: string, tunable: Tunable): string {
  const parts = [
    T.current(formatValue(key, tunable.value)),
    T.byDefault(formatValue(key, tunable.default)),
  ];
  const { min, max } = tunable;
  if (min !== undefined && max !== undefined) {
    parts.push(T.range(formatValue(key, min), formatValue(key, max)));
  } else if (min !== undefined) {
    parts.push(T.atLeast(formatValue(key, min)));
  } else if (max !== undefined) {
    parts.push(T.atMost(formatValue(key, max)));
  }
  return parts.join(" · ");
}

function problemText(key: string, tunable: Tunable, problem: Problem): string {
  switch (problem) {
    case "type":
      return tunable.type === "integer" && unitOf(key) !== "bytes" ? T.notInteger : T.notType;
    case "min":
      return T.tooSmall(formatValue(key, tunable.min ?? 0));
    case "max":
      return T.tooLarge(formatValue(key, tunable.max ?? 0));
    case "choice":
      return T.notChoice;
  }
}

/** The input of one tunable: a checkbox, a choice, a size with its unit, or a number. */
function Field({
  name,
  tunable,
  draft,
  onEdit,
}: {
  name: string;
  tunable: Tunable;
  draft: Draft | undefined;
  onEdit: (draft: Draft) => void;
}) {
  const shown = setValue(tunable);
  const title = <span class="description">{TUNABLE_LABELS[name] ?? tunable.description}</span>;
  const description = <code class="key">{name}</code>;
  if (tunable.type === "boolean") {
    const checked = typeof draft === "boolean" ? draft : shown === true;
    return (
      <label class="field toggle">
        <input
          type="checkbox"
          checked={checked}
          onChange={(event) => onEdit((event.currentTarget as HTMLInputElement).checked)}
        />
        {title}
        {description}
      </label>
    );
  }
  if (tunable.choices !== undefined) {
    const value = typeof draft === "string" ? draft : String(shown);
    return (
      <label class="field">
        {title}
        {description}
        <select
          value={value}
          onChange={(event) => onEdit((event.currentTarget as HTMLSelectElement).value)}
        >
          {tunable.choices.map((choice) => (
            <option key={choice} value={choice}>
              {choice}
            </option>
          ))}
        </select>
      </label>
    );
  }
  const unit = unitOf(name);
  if (unit === "bytes" && typeof shown === "number") {
    const text = typeof draft === "string" ? draft : sizeDraft(shown);
    const match = /^(.*?)\s*(B|KB|MB|GB|TB)\s*$/.exec(text);
    const amount = match?.[1] ?? text;
    const size = match?.[2] ?? "B";
    return (
      <label class="field">
        {title}
        {description}
        <span class="value">
          <input
            inputMode="decimal"
            autocomplete="off"
            value={amount}
            onInput={(event) =>
              onEdit(`${(event.currentTarget as HTMLInputElement).value} ${size}`)
            }
          />
          <select
            aria-label={T.unitOf(name)}
            value={size}
            onChange={(event) =>
              onEdit(`${amount} ${(event.currentTarget as HTMLSelectElement).value}`)
            }
          >
            {SIZE_UNITS.map(([unitName]) => (
              <option key={unitName} value={unitName}>
                {unitName}
              </option>
            ))}
          </select>
        </span>
      </label>
    );
  }
  const value = typeof draft === "string" ? draft : String(shown);
  return (
    <label class="field">
      {title}
      {description}
      <span class="value">
        <input
          inputMode={tunable.type === "integer" ? "numeric" : "decimal"}
          autocomplete="off"
          value={value}
          onInput={(event) => onEdit((event.currentTarget as HTMLInputElement).value)}
        />
        {unit !== null && UNIT_LABELS[unit] !== "" && <span>{UNIT_LABELS[unit]}</span>}
      </span>
    </label>
  );
}
