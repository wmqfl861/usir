// SPDX-License-Identifier: AGPL-3.0-only
// What stands in place of a page that cannot be drawn. Without it, an error while drawing
// leaves on the screen what was there before, and nothing there answers any more.

import { Component, type ComponentChildren } from "preact";
import { COMMON_TEXT as C } from "./strings.ts";

export class Guard extends Component<{ children: ComponentChildren }, { error: string | null }> {
  override state = { error: null };

  static override getDerivedStateFromError(error: unknown) {
    return { error: String(error) };
  }

  override render() {
    const { error } = this.state;
    if (error === null) {
      return this.props.children;
    }
    return (
      <>
        <div class="notice" role="alert">
          <p>{C.broken}</p>
          <p class="ids">{error}</p>
        </div>
        <button type="button" onClick={() => this.setState({ error: null })}>
          {C.drawAgain}
        </button>
      </>
    );
  }
}
