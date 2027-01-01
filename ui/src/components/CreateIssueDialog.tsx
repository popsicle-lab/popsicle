import { useEffect, useState } from "react";
import {
  createIssue,
  getCreateIssueFormOptions,
  scanProductTaskGraph,
  type CreateIssueFormOptions,
  type IssueInfo,
  type TaskNode,
} from "../hooks/useApi";
import { useLoad } from "../hooks/useLoad";
import { useLocale } from "../i18n/LocaleContext";
import { useT } from "../i18n/t";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { problem } from "../lib/api";
import { issueTypeLabel, workflowProfileLabel } from "../lib/issueLabels";
import { Button } from "@/components/ui/button";
import { NativeSelect } from "@/components/ui/native-select";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";

function defaultPipelineForType(
  issueType: string,
  options: CreateIssueFormOptions | null
): string {
  if (!options) return "";
  return options.default_pipeline_by_type[issueType] ?? "";
}

export function CreateIssueDialog({
  onClose,
  onCreated,
}: {
  onClose: () => void;
  onCreated: (issue: IssueInfo) => void;
}) {
  const { m } = useLocale();
  const t = useT();
  const topics = useLoad<{ topics: { id: string; title: string; closed: boolean }[] }>("/v1/topics");
  const issues = useLoad<{ issues: IssueInfo[] }>("/v1/views/issues");
  const [topic, setTopic] = useState("");
  const [after, setAfter] = useState("");
  const [formOptions, setFormOptions] = useState<CreateIssueFormOptions | null>(
    null
  );
  const [taskOptions, setTaskOptions] = useState<TaskNode[]>([]);
  const [issueType, setIssueType] = useState("technical");
  const [title, setTitle] = useState("");
  const [productId, setProductId] = useState("");
  const [pipeline, setPipeline] = useState("");
  const [description, setDescription] = useState("");
  const [linkedTaskIds, setLinkedTaskIds] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    getCreateIssueFormOptions()
      .then((opts) => {
        setFormOptions(opts);
        setProductId(opts.default_product);
        setPipeline(defaultPipelineForType("technical", opts));
        setTaskOptions(
          opts.task_options.map((t) => ({
            task_id: t.task_id,
            title: t.title,
            journey_stage: t.journey_stage,
            product: opts.default_product,
            file_path: "",
            related_next_tasks: [],
            related_intents: [],
          }))
        );
      })
      .catch(() => {
        setProductId("cli-ux");
      });
  }, []);

  useEffect(() => {
    if (!productId) return;
    scanProductTaskGraph(productId)
      .then((g) => setTaskOptions(g.nodes))
      .catch(() => setTaskOptions([]));
    setLinkedTaskIds([]);
  }, [productId]);

  const toggleLinkedTask = (taskId: string) => {
    setLinkedTaskIds((prev) =>
      prev.includes(taskId)
        ? prev.filter((id) => id !== taskId)
        : [...prev, taskId]
    );
  };

  const handleTypeChange = (nextType: string) => {
    setIssueType(nextType);
    setPipeline(defaultPipelineForType(nextType, formOptions));
  };

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoading(true);
    setError(null);
    try {
      const issue = await createIssue({
        issueType,
        title,
        productId,
        pipeline: pipeline || undefined,
        description,
        linkedTaskIds: linkedTaskIds.length > 0 ? linkedTaskIds : undefined,
        topic: topic || undefined,
        after: after ? [after] : undefined,
      });
      onCreated(issue);
    } catch (err: unknown) {
      setError(problem(err));
    } finally {
      setLoading(false);
    }
  };

  const issueTypes = ["product", "technical", "bug", "idea"] as const;

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[84vh] overflow-y-auto sm:max-w-xl">
      <DialogHeader>
        <DialogTitle>{m.issues.createTitle}</DialogTitle>
      </DialogHeader>
      {formOptions?.workflow_profile && (
        <p className="mb-2 text-xs text-muted-foreground">
          {m.issues.workflowProfile}:{" "}
          <span className="text-muted-foreground">
            {workflowProfileLabel(formOptions.workflow_profile, m)}
          </span>
        </p>
      )}
      <form onSubmit={submit} className="grid gap-3">
        <div className="grid grid-cols-2 gap-2">
          <label className="grid gap-1 text-xs text-muted-foreground">
            {m.issues.createType}
            <NativeSelect
              className="w-full"
              value={issueType}
              onChange={(e) => handleTypeChange(e.target.value)}
            >
              {issueTypes.map((t) => (
                <option key={t} value={t}>
                  {issueTypeLabel(t, m)}
                </option>
              ))}
            </NativeSelect>
          </label>
          <label className="grid gap-1 text-xs text-muted-foreground">
            {m.issues.createPipeline}
            <NativeSelect
              className="w-full"
              value={pipeline}
              onChange={(e) => setPipeline(e.target.value)}
            >
              <option value="">{m.issues.createPipelineNone}</option>
              {(formOptions?.pipeline_options ?? []).map((p) => (
                <option key={p} value={p}>
                  {p}
                </option>
              ))}
            </NativeSelect>
          </label>
        </div>
        <label className="grid gap-1 text-xs text-muted-foreground">
          {m.issues.createTitleLabel}
          <Input
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            autoFocus
            required
            className="mt-1"
          />
        </label>
        <label className="grid gap-1 text-xs text-muted-foreground">
          {m.issues.createProduct}
          <NativeSelect
              className="w-full"
            value={productId}
            onChange={(e) => setProductId(e.target.value)}
            required
          >
            {(formOptions?.product_options ?? [productId].filter(Boolean)).map(
              (p) => (
                <option key={p} value={p}>
                  {p}
                </option>
              )
            )}
          </NativeSelect>
          <span className="mt-1 block text-xs text-muted-foreground">
            {m.issues.createProductHint}
          </span>
        </label>
        <div className="grid grid-cols-2 gap-2">
          <label className="grid gap-1 text-xs text-muted-foreground">
            {t("并入议题", "Topic")}
            <NativeSelect className="w-full" value={topic} onChange={(e) => setTopic(e.target.value)}>
              <option value="">{t("不并入", "None")}</option>
              {topics.data?.topics
                .filter((x) => !x.closed)
                .map((x) => (
                  <option key={x.id} value={x.id}>
                    {x.title}
                  </option>
                ))}
            </NativeSelect>
          </label>
          <label className="grid gap-1 text-xs text-muted-foreground">
            {t("要等哪个 issue 完成", "Waits for")}
            <NativeSelect className="w-full" value={after} onChange={(e) => setAfter(e.target.value)}>
              <option value="">{t("不用等", "None")}</option>
              {issues.data?.issues
                .filter((i) => i.status !== "done")
                .map((i) => (
                  <option key={i.key} value={i.key}>
                    {i.key} {i.title}
                  </option>
                ))}
            </NativeSelect>
          </label>
        </div>
        <div className="text-xs text-muted-foreground">
          <span>{m.issues.createTasks}</span>
          <span className="mt-1 block text-xs text-muted-foreground">
            {m.issues.createTasksHint}
          </span>
          <div className="mt-1 max-h-32 space-y-1 overflow-y-auto rounded-md border p-2">
            {taskOptions.length === 0 ? (
              <p className="text-xs text-muted-foreground">
                {m.issues.createEpicNone}
              </p>
            ) : (
              taskOptions.map((t) => (
                <label
                  key={t.task_id}
                  className="flex cursor-pointer items-center gap-2 rounded px-1 py-0.5 hover:bg-muted"
                >
                  <input
                    type="checkbox"
                    checked={linkedTaskIds.includes(t.task_id)}
                    onChange={() => toggleLinkedTask(t.task_id)}
                  />
                  <span className="font-mono text-xs text-primary">
                    {t.task_id}
                  </span>
                  <span className="min-w-0 flex-1 truncate text-xs">
                    {t.title}
                  </span>
                </label>
              ))
            )}
          </div>
        </div>
        <label className="grid gap-1 text-xs text-muted-foreground">
          {m.issues.createDescription}
          <Textarea
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            rows={2}
            className="mt-1 resize-y"
          />
        </label>
        {error && (
          <div role="alert" className="error-box">{error}</div>
        )}
        <Button
          type="submit"
          disabled={loading || !title.trim() || !productId.trim()}
          size="sm" className="w-fit"
        >
          {loading ? m.issues.creating : m.issues.createSubmit}
        </Button>
      </form>
      </DialogContent>
    </Dialog>
  );
}
