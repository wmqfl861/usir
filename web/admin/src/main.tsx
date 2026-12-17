// SPDX-License-Identifier: AGPL-3.0-only
import { render } from "preact";
import { AdminApi } from "./api.ts";
import { App } from "./app.tsx";
import { DirectoryApi } from "./directory.ts";
import "./styles.css";

const root = document.getElementById("app");
if (root !== null) {
  const fetcher = (input: string, init: RequestInit) => fetch(input, init);
  const api = new AdminApi(fetcher);
  render(<App api={api} directory={new DirectoryApi(api, fetcher)} window={window} />, root);
}
