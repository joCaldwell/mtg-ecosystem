import { Component, type ReactNode } from "react";
import { Button, EmptyState, Page } from "../ui/index.ts";

/** A failed render must leave an understandable recovery action. */
export class ErrorBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() { return { failed: true }; }
  componentDidCatch(error: Error) { console.error(error); }
  render() {
    return this.state.failed ? <main id="main-content" tabIndex={-1}><Page><EmptyState heading="h1" icon="warning" title="Something went wrong. Your decks are safe."
      action={<Button variant="primary" onClick={() => window.location.reload()}>Reload</Button>} /></Page></main> : this.props.children;
  }
}
