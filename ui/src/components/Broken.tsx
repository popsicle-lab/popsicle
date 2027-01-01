import { Component, type ReactNode } from "react";
import { Button } from "@/components/ui/button";

interface Props {
  title: string;
  again: string;
  children: ReactNode;
}

/** A page that fails says so; the navigation beside it stays. */
export class Broken extends Component<Props, { error: Error | null }> {
  state = { error: null as Error | null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <div className="page space-y-3" role="alert">
        <h1 className="page-title">{this.props.title}</h1>
        <div className="error-box">{error.message}</div>
        <Button variant="outline" onClick={() => window.location.reload()}>
          {this.props.again}
        </Button>
      </div>
    );
  }
}
