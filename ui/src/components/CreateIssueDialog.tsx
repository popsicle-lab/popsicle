import { useEffect, useState } from "react";
import { X } from "lucide-react";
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
import { problem } from "../lib/api";
import { issueTypeLabel, workflowProfileLabel } from "../lib/issueLabels";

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
    <div className="overlay" onMouseDown={onClose}>
    <div
      className="palette max-h-[84vh] overflow-y-auto p-5"
      role="dialog"
      aria-label={m.issues.createTitle}
      onMouseDown={(e) => e.stopPropagation()}
      onKeyDown={(e) => e.key === "Escape" && onClose()}
    >
      <div className="mb-3 flex items-center justify-between">
        <h3 className="text-[13px] font-semibold">{m.issues.createTitle}</h3>
        <button
          type="button"
          onClick={onClose}
          className="btn btn-ghost text-[var(--text-muted)]"
        >
          <X size={16} />
        </button>
      </div>
      {formOptions?.workflow_profile && (
        <p className="mb-2 text-[11px] text-[var(--text-muted)]">
          {m.issues.workflowProfile}:{" "}
          <span className="text-[var(--text-secondary)]">
            {workflowProfileLabel(formOptions.workflow_profile, m)}
          </span>
        </p>
      )}
      <form onSubmit={submit} className="grid gap-2.5">
        <div className="grid grid-cols-2 gap-2">
          <label className="text-[12px] text-[var(--text-secondary)]">
            {m.issues.createType}
            <select
              value={issueType}
              onChange={(e) => handleTypeChange(e.target.value)}
              className="input mt-1"
            >
              {issueTypes.map((t) => (
                <option key={t} value={t}>
                  {issueTypeLabel(t, m)}
                </option>
              ))}
            </select>
          </label>
          <label className="text-[12px] text-[var(--text-secondary)]">
            {m.issues.createPipeline}
            <select
              value={pipeline}
              onChange={(e) => setPipeline(e.target.value)}
              className="input mt-1"
            >
              <option value="">{m.issues.createPipelineNone}</option>
              {(formOptions?.pipeline_options ?? []).map((p) => (
                <option key={p} value={p}>
                  {p}
                </option>
              ))}
            </select>
          </label>
        </div>
        <label className="text-[12px] text-[var(--text-secondary)]">
          {m.issues.createTitleLabel}
          <input
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            autoFocus
            required
            className="input mt-1"
          />
        </label>
        <label className="text-[12px] text-[var(--text-secondary)]">
          {m.issues.createProduct}
          <select
            value={productId}
            onChange={(e) => setProductId(e.target.value)}
            className="input mt-1"
            required
          >
            {(formOptions?.product_options ?? [productId].filter(Boolean)).map(
              (p) => (
                <option key={p} value={p}>
                  {p}
                </option>
              )
            )}
          </select>
          <span className="mt-1 block text-[11px] text-[var(--text-muted)]">
            {m.issues.createProductHint}
          </span>
        </label>
        <div className="grid grid-cols-2 gap-2">
          <label className="text-[12px] text-[var(--text-secondary)]">
            {t("并入议题", "Topic")}
            <select value={topic} onChange={(e) => setTopic(e.target.value)} className="input mt-1">
              <option value="">{t("不并入", "None")}</option>
              {topics.data?.topics
                .filter((x) => !x.closed)
                .map((x) => (
                  <option key={x.id} value={x.id}>
                    {x.title}
                  </option>
                ))}
            </select>
          </label>
          <label className="text-[12px] text-[var(--text-secondary)]">
            {t("要等哪个 issue 完成", "Waits for")}
            <select value={after} onChange={(e) => setAfter(e.target.value)} className="input mt-1">
              <option value="">{t("不用等", "None")}</option>
              {issues.data?.issues
                .filter((i) => i.status !== "done")
                .map((i) => (
                  <option key={i.key} value={i.key}>
                    {i.key} {i.title}
                  </option>
                ))}
            </select>
          </label>
        </div>
        <div className="text-[12px] text-[var(--text-secondary)]">
          <span>{m.issues.createTasks}</span>
          <span className="mt-1 block text-[11px] text-[var(--text-muted)]">
            {m.issues.createTasksHint}
          </span>
          <div className="mt-1 max-h-32 space-y-1 overflow-y-auto rounded-[var(--radius-sm)] border border-[var(--border)] p-2">
            {taskOptions.length === 0 ? (
              <p className="text-[11px] text-[var(--text-muted)]">
                {m.issues.createEpicNone}
              </p>
            ) : (
              taskOptions.map((t) => (
                <label
                  key={t.task_id}
                  className="flex cursor-pointer items-center gap-2 rounded px-1 py-0.5 hover:bg-[var(--bg-hover)]"
                >
                  <input
                    type="checkbox"
                    checked={linkedTaskIds.includes(t.task_id)}
                    onChange={() => toggleLinkedTask(t.task_id)}
                  />
                  <span className="font-mono text-[11px] text-[#93c5fd]">
                    {t.task_id}
                  </span>
                  <span className="min-w-0 flex-1 truncate text-[12px]">
                    {t.title}
                  </span>
                </label>
              ))
            )}
          </div>
        </div>
        <label className="text-[12px] text-[var(--text-secondary)]">
          {m.issues.createDescription}
          <textarea
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            rows={2}
            className="input mt-1 resize-y"
          />
        </label>
        {error && (
          <p className="text-[13px] text-[var(--accent-red)]">{error}</p>
        )}
        <button
          type="submit"
          disabled={loading || !title.trim() || !productId.trim()}
          className="btn btn-primary w-fit"
        >
          {loading ? m.issues.creating : m.issues.createSubmit}
        </button>
      </form>
    </div>
    </div>
  );
}
