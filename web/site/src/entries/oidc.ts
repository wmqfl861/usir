// SPDX-License-Identifier: AGPL-3.0-only
// The script of /oidc, inlined into the page by tools/build.ts.

import { handBack } from "../oidc.ts";

handBack(document, location, history, (url) => location.assign(url), navigator.languages);
