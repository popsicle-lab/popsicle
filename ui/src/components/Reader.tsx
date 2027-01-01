import { useRef, type ReactNode } from "react";
import { ArrowLeft } from "lucide-react";
import { MarkdownWithMermaid } from "./MarkdownWithMermaid";
import { Toc } from "./Toc";
import { Button } from "@/components/ui/button";

interface Props {
  back?: { label: string; go: () => void };
  title: ReactNode;
  /** Under the title: what kind of text it is, whether it holds, where it is. */
  about?: ReactNode;
  content: string;
  /** Under the contents, on the right. */
  aside?: ReactNode;
  children?: ReactNode;
}

/** A long text: its contents beside it, lines one can read. */
export function Reader({ back, title, about, content, aside, children }: Props) {
  const text = useRef<HTMLDivElement>(null);
  // The title is said above already.
  const body = content.replace(/^---[\s\S]*?\n---\n/, "").replace(/^\s*# .*\n/, "");
  return (
    <div className="grid items-start gap-x-10 gap-y-6 lg:grid-cols-[minmax(0,1fr)_15rem]">
      <div className="min-w-0 space-y-4">
        {back && (
          <Button variant="ghost" size="sm" className="-ml-2.5" onClick={back.go}>
            <ArrowLeft /> {back.label}
          </Button>
        )}
        <header className="space-y-1.5">
          <h1 className="page-title">{title}</h1>
          {about && <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">{about}</div>}
        </header>
        <div ref={text}>
          <MarkdownWithMermaid content={body} />
        </div>
        {children}
      </div>
      <aside className="space-y-6 max-lg:order-first lg:sticky lg:top-7 lg:max-h-[calc(100vh-4rem)] lg:overflow-y-auto">
        <div className="max-lg:hidden">
          <Toc of={text} content={body} />
        </div>
        {aside && <div className="max-lg:hidden">{aside}</div>}
      </aside>
    </div>
  );
}
