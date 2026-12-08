import { Component, type ReactNode } from "react";
import { Button, ErrorPanel, Icon, Page } from "../ui/index.ts";

/** A failed render must leave an understandable recovery action. */
export class ErrorBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() { return { failed: true }; }
  componentDidCatch(error: Error) { console.error(error); }
  render() {
    return this.state.failed ? <main id="main-content" tabIndex={-1}><Page><ErrorPanel heading="h1" title="Something went wrong on this page" action={<Button size="sm" icon={<Icon name="retry" />} onClick={() => window.location.reload()}>Reload</Button>}>Your decks are safe.</ErrorPanel></Page></main> : this.props.children;
  }
}
