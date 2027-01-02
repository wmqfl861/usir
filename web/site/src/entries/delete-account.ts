// SPDX-License-Identifier: AGPL-3.0-only
// The script of /delete-account and /en/delete-account, inlined into the pages by
// tools/build.ts.

import { DeletionPage } from "../deletion.ts";

new DeletionPage(document, {
  place: location,
  history,
  device: navigator,
  leave: (url) => location.assign(url),
  fetch: (url, init) => fetch(url, init),
  now: () => Date.now(),
}).start();
