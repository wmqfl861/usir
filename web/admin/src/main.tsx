// SPDX-License-Identifier: AGPL-3.0-only
import { render } from "preact";
import { AdminApi } from "./api.ts";
import { App } from "./app.tsx";
import "./styles.css";

const root = document.getElementById("app");
if (root !== null) {
  render(<App api={new AdminApi((input, init) => fetch(input, init))} window={window} />, root);
}
