// SPDX-License-Identifier: AGPL-3.0-only
// Whether this server is behind (getUpdates in contracts/http/admin-auth.yaml). Nobody
// knows who runs a server, so nobody can write to its operator when a hole is closed:
// each server looks for itself, and its backend says so (docs/adr/0019-newer-versions.md).

import { useEffect, useState } from "preact/hooks";
import { type AdminApi, ApiError } from "./api.ts";
import type { Read } from "./ui.tsx";

export interface Updates {
  /** The version this server runs, and its day. */
  release: number;
  date: string;
  /** Whether the server looks for newer ones. */
  checking: boolean;
  /** When it last got an answer; missing before the first. */
  checked_ts?: number;
  /** ``security``: a version since this server's closed a hole, which it still has. */
  newer?: { release: number; date: string; security: boolean };
}

/** Read once the operator is signed in, and again on demand. */
export function useUpdates(api: AdminApi, signedIn: boolean, onSessionEnded: () => void) {
  const [updates, setUpdates] = useState<Read<Updates>>(null);
  const [round, setRound] = useState(0);
  useEffect(() => {
    if (!signedIn) {
      setUpdates(null);
      return;
    }
    let cancelled = false;
    api.call<Updates>("GET", "/updates").then(
      (answer) => {
        if (!cancelled) {
          setUpdates({ value: answer });
        }
      },
      (error: unknown) => {
        if (cancelled) {
          return;
        }
        if (error instanceof ApiError && error.needsLogin) {
          onSessionEnded();
        } else {
          setUpdates((known) => known ?? { failed: true });
        }
      },
    );
    return () => {
      cancelled = true;
    };
  }, [api, signedIn, round]);
  return { updates, readUpdates: () => setRound((n) => n + 1) };
}
