// SPDX-License-Identifier: AGPL-3.0-only
// Whether what is written here arrives at other servers, and whether the relay and the
// community directory answer (admin-governance.yaml, getServerCondition). As with the rest of
// the server's condition (condition.tsx), what needs the operator goes on top of the first page
// and how each of them is further down. One thing can be done from here: once the network is
// back, have the server try again at once those that something waits for (retryWaitingServers).

import type { JSX } from "preact";
import { useEffect, useState } from "preact/hooks";
import type { AdminApi } from "./api.ts";
import { failing, Steps, type StepTexts } from "./condition-parts.tsx";
import type { Asked, OtherServers, ServerCondition } from "./governance.ts";
import {
  adminNotice,
  formatTime,
  CONNECTIONS_TEXT as N,
  sentences,
  CONDITION_TEXT as T,
} from "./strings.ts";
import { Failure, type Read, useFailure } from "./ui.tsx";

const RETRY_PATH = "/waiting_servers/retry";
/** How long after a new try the page looks what became of it. */
const LOOK_AGAIN_MS = 5000;

/** The button that has the server try again at once. `onTried`: looks how it went. */
export function TryAgain({
  api,
  onTried,
  onSessionEnded,
}: {
  api: AdminApi;
  onTried: () => void;
  onSessionEnded: () => void;
}) {
  const [asking, setAsking] = useState(false);
  const [tried, setTried] = useState<{ count: number } | null>(null);
  const { failure, fail, clear } = useFailure(onSessionEnded, adminNotice);

  useEffect(() => {
    if (tried === null) {
      return;
    }
    const timer = setTimeout(onTried, LOOK_AGAIN_MS);
    return () => clearTimeout(timer);
  }, [tried]);

  const retry = async () => {
    clear();
    setAsking(true);
    try {
      const { tried: count } = await api.call<{ v: 1; tried: number }>("POST", RETRY_PATH);
      setTried({ count });
    } catch (error) {
      setTried(null);
      fail(error);
    }
    setAsking(false);
  };

  return (
    <>
      <p class="actions">
        <button type="button" disabled={asking} onClick={retry}>
          {N.retry}
        </button>
      </p>
      {tried !== null && <p class="done">{N.trying(tried.count)}</p>}
      <Failure text={failure} />
    </>
  );
}

/** For ConditionNotice: nothing arrives at any other server. */
export function ServersFailing({
  servers,
  retry,
}: {
  servers: OtherServers | undefined;
  retry: JSX.Element;
}) {
  return (
    <>
      <p>
        <strong>{N.serversFailing}</strong> {servers !== undefined && arriving(servers)}
      </p>
      <p>{N.serversFailingWhy}</p>
      {servers !== undefined && <Which servers={servers} />}
      <Steps run={N.serversRun} command={N.command} hint={N.serversHint} />
      <p>{N.serversAgain}</p>
      {retry}
    </>
  );
}

/** For ConditionNotice: the relay does not answer, or does not say how much it relays. */
export function RelayFailing({ relay }: { relay: Asked | undefined }) {
  const uncounted = relay?.failure?.step === "reports";
  return (
    <>
      <p>
        <strong>{uncounted ? N.relayUncounted : N.relayFailing}</strong>{" "}
        {failing(relay, N.relaySteps)}
      </p>
      <p>{uncounted ? N.relayUncountedWhy : N.relayWhy}</p>
      <Steps run={N.relayRun} command={N.command}>
        <p>{N.relayRestart}</p>
        <pre>{N.relayCommand}</pre>
      </Steps>
    </>
  );
}

/** For ConditionNotice: the community directory does not answer. */
export function DirectoryFailing({
  directory,
}: {
  directory: ServerCondition["directory"] | undefined;
}) {
  // A fault of its own, or of the proxy in front of it.
  const behind = directory?.failure?.detail.startsWith("HTTP 5");
  return (
    <>
      <p>
        <strong>{N.directoryFailing}</strong> {failing(directory, N.directorySteps)}
      </p>
      <p>{N.directoryWhy}</p>
      {directory?.ours ? (
        <Steps run={N.directoryOurs} command={N.command}>
          <pre>{N.directoryLogCommand}</pre>
        </Steps>
      ) : (
        <>
          <p>{sentences(behind ? T.behind : T.cutOff(directory?.host ?? ""), T.again)}</p>
          <Steps run={N.directoryOff} command={N.directoryOffCommand} />
        </>
      )}
    </>
  );
}

/** How each of them is, of those that this server has. */
export function ConnectionsSection({
  read,
  retry,
}: {
  read: Read<ServerCondition>;
  retry: JSX.Element;
}) {
  if (read === null || "failed" in read) {
    return null;
  }
  const { servers, relay, directory } = read.value;
  if (servers === undefined && relay === undefined && directory === undefined) {
    return null;
  }
  return (
    <section class="connections">
      <h3>{N.title}</h3>
      <ul>
        {servers !== undefined && (
          <li data-connection="servers">
            {N.servers(arriving(servers))}
            {servers.waiting.length > 0 && (
              <>
                <Which servers={servers} />
                {retry}
              </>
            )}
          </li>
        )}
        {relay !== undefined && (
          <li data-connection="relay">{N.relay(answering(relay, N.relayUntried, N.relaySteps))}</li>
        )}
        {directory !== undefined && (
          <li data-connection="directory">
            {N.directory(
              directory.host,
              answering(directory, N.directoryUntried, N.directorySteps),
            )}
          </li>
        )}
      </ul>
      <p class="hint">{N.hint}</p>
    </section>
  );
}

/** How many servers wait, and of when the last is that has arrived at any. */
function arriving({ arrived_ts, waiting, more }: OtherServers): string {
  const count = waiting.length + more;
  return sentences(
    count === 0 ? N.noneWaiting : N.waiting(count),
    arrived_ts === undefined ? count > 0 && N.nothingArrived : N.arrived(formatTime(arrived_ts)),
  );
}

function answering(asked: Asked, untried: string, steps: StepTexts): string {
  if (asked.failure !== undefined) {
    return failing(asked, steps);
  }
  return asked.worked_ts === undefined ? untried : N.answered(formatTime(asked.worked_ts));
}

/** Which servers something waits for. */
function Which({ servers: { waiting, more } }: { servers: OtherServers }) {
  return (
    <details>
      <summary>{N.which}</summary>
      <ul>
        {waiting.map(({ server_name, since_ts, next_ts }) => (
          <li key={server_name}>
            {N.server(server_name, formatTime(since_ts), formatTime(next_ts))}
          </li>
        ))}
        {more > 0 && <li>{N.more(more)}</li>}
      </ul>
    </details>
  );
}
