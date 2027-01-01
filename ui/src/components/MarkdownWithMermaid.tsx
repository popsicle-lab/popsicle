import type { Components } from "react-markdown";
import Markdown from "react-markdown";
import rehypeHighlight from "rehype-highlight";
import remarkGfm from "remark-gfm";
import { MermaidRenderer } from "./MermaidRenderer";

interface Props {
  content: string;
  className?: string;
}

const components: Components = {
  code({ className, children, ...props }) {
    if (/language-mermaid/.test(className ?? "")) {
      return <MermaidRenderer chart={String(children).replace(/\n$/, "")} className="not-prose my-4 overflow-x-auto rounded-md border bg-background p-3" />;
    }
    return (
      <code className={className} {...props}>
        {children}
      </code>
    );
  },
  table: ({ children }) => (
    <div className="overflow-x-auto">
      <table>{children}</table>
    </div>
  ),
};

export function MarkdownWithMermaid({ content, className = "prose" }: Props) {
  return (
    <div className={className}>
      <Markdown remarkPlugins={[remarkGfm]} rehypePlugins={[[rehypeHighlight, { plainText: ["mermaid", "intent"] }]]} components={components}>
        {content}
      </Markdown>
    </div>
  );
}
