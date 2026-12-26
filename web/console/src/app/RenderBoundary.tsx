import { Component, type ReactNode } from "react";

export class RenderBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() { return { failed: true }; }

  render() {
    if (!this.state.failed) return this.props.children;
    return (
      <section role="alert" className="mx-auto max-w-lg space-y-3 p-6">
        <h2 className="text-lg font-semibold">页面显示遇到问题</h2>
        <p className="text-sm text-muted-foreground">可以重试当前页面，或重新加载控制台并再次登录。</p>
        <div className="flex gap-4 text-sm underline">
          <button type="button" onClick={() => this.setState({ failed: false })}>重试当前页面</button>
          <button type="button" onClick={() => window.location.reload()}>重新加载控制台</button>
        </div>
      </section>
    );
  }
}
