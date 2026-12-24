// SPDX-License-Identifier: AGPL-3.0-only
import { render } from "preact";
import { AdminApi } from "./api.ts";
import { App } from "./app.tsx";
import { DirectoryApi } from "./directory.ts";
import { LANG_TAG, LANGUAGE } from "./language.ts";
import { TEXT } from "./strings.ts";
import "./styles.css";

document.documentElement.lang = LANG_TAG[LANGUAGE];
document.title = TEXT.title;

const root = document.getElementById("app");
if (root !== null) {
  const fetcher = (input: string, init: RequestInit) => fetch(input, init);
  const api = new AdminApi(fetcher);
  render(<App api={api} directory={new DirectoryApi(api, fetcher)} window={window} />, root);
}
