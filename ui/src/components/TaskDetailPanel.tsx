import { problem } from "../lib/api";
import { useEffect, useState } from "react";
import { MarkdownWithMermaid } from "./MarkdownWithMermaid";
import { ArrowLeft } from "lucide-react";
import { readTaskContent, type TaskFull } from "../hooks/useApi";
import { FrontmatterSidebar } from "./FrontmatterSidebar";
import { Loading } from "./Loading";
import { backLabel, type Page } from "../app/router";
import { useT } from "../i18n/t";
import { productOfRule, ruleIdOf } from "../lib/productMap";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";

interface Props {
  product: string;
  taskId: string;
  returnTo?: Page;
  setPage: (p: Page) => void;
  showBack?: boolean;
}

export function TaskDetailPanel({
  product,
  taskId,
  returnTo,
  setPage,
  showBack,
}: Props) {
  const t = useT();
  const [task, setTask] = useState<TaskFull | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setError(null);
    readTaskContent(taskId, product)
      .then(setTask)
      .catch((e) => setError(problem(e)));
  }, [taskId, product]);

  if (error) {
    return (
      <div className="card border-destructive/40 bg-destructive/10 p-4 text-sm text-destructive">
        {error}
      </div>
    );
  }
  if (!task) {
    return <div className="card"><Loading rows={8} /></div>;
  }

  const rawIntents = task.frontmatter.related_intents;
  const relatedIntents = Array.isArray(rawIntents)
    ? rawIntents.map(String)
    : typeof rawIntents === "string"
      ? [rawIntents]
      : [];

  return (
    <div className="flex flex-col gap-3">
      {showBack && (
        <Button
          type="button"
          onClick={() =>
            setPage(
              returnTo ?? {
                kind: "products",
                product,
                tab: "tasks",
                taskId,
              }
            )
          }
          variant="ghost" size="sm" className="w-fit gap-1.5 px-0"
        >
          <ArrowLeft size={15} /> {backLabel(returnTo, t)}
        </Button>
      )}
      <div className="grid items-start gap-4 min-[900px]:grid-cols-[minmax(0,1fr)_17rem]">
        <div className="min-w-0">
          <p className="font-mono text-xs text-primary">{task.task_id}</p>
          <h2 className="mb-3 text-base font-semibold leading-snug">{task.title}</h2>
          <div className="card p-5">
            <MarkdownWithMermaid content={task.body} />
          </div>
          {relatedIntents.length > 0 && (
            <div className="mt-3">
              <h3 className="section-title mb-2">{t("相关规则", "Related rules")}</h3>
              <div className="flex flex-wrap gap-1.5">
                {relatedIntents.map((ref) => (
                  <Badge
                    key={ref}
                    render={<button type="button" />}
                    variant="info"
                    onClick={() => {
                      const rule = ruleIdOf(ref, product);
                      setPage({ kind: "products", product: productOfRule(rule), tab: "map", rule });
                    }}
                    className="font-mono hover:underline"
                  >
                    {ref}
                  </Badge>
                ))}
              </div>
            </div>
          )}
        </div>
        <FrontmatterSidebar data={task.frontmatter} />
      </div>
    </div>
  );
}
