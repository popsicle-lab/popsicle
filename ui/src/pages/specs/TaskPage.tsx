import type { Navigate, Page } from "../../app/router";
import { backLabel } from "../../app/router";
import { Loading } from "../../components/Loading";
import { Reader } from "../../components/Reader";
import type { TaskFull } from "../../hooks/useApi";
import { useLoad } from "../../hooks/useLoad";
import { useT } from "../../i18n/t";
import { productOfRule, ruleIdOf } from "../../lib/productMap";
import { recordsIn } from "../../lib/specs";

const list = (v: unknown): string[] => (Array.isArray(v) ? v.map(String) : typeof v === "string" ? [v] : []);

/** One user task, with the rules and decisions behind it. */
export function TaskPage({ product, taskId, returnTo, navigate }: { product: string; taskId: string; returnTo?: Page; navigate: Navigate }) {
  const t = useT();
  const { data: task, error } = useLoad<TaskFull>(`/v1/files/task?id=${encodeURIComponent(taskId)}&product=${encodeURIComponent(product)}`);
  if (error) {
    return (
      <div className="page">
        <div className="error-box">{error}</div>
      </div>
    );
  }
  if (!task) {
    return (
      <div className="page">
        <div className="card">
          <Loading rows={10} />
        </div>
      </div>
    );
  }
  const front = task.frontmatter;
  const rules = list(front.related_intents);
  const next = list(front.related_next_tasks);
  const limits = list(front.limits);
  const needs = list(front.prerequisites);
  const link = "block text-left text-primary hover:underline";
  return (
    <div className="page">
      <Reader
        back={{ label: backLabel(returnTo, t), go: () => navigate(returnTo ?? { kind: "products", product, tab: "tasks" }) }}
        title={task.title}
        about={
          <>
            <span className="font-mono">{task.task_id}</span>
            <span>{product}</span>
            <span>{t(`核对于 ${String(front.last_verified ?? "—")}`, `verified ${String(front.last_verified ?? "—")}`)}</span>
          </>
        }
        content={task.body}
        aside={
          <div className="space-y-5 text-sm">
            {needs.length > 0 && <Words title={t("要先有", "Needs")} list={needs} />}
            {limits.length > 0 && <Words title={t("限制", "Limits")} list={limits} />}
            {rules.length > 0 && (
              <section>
                <h2 className="section-title">{t("相关规则", "Rules")}</h2>
                {rules.map((ref) => {
                  const rule = ruleIdOf(ref, product);
                  return (
                    <button key={ref} type="button" className={`${link} font-mono text-xs break-all`} onClick={() => navigate({ kind: "products", product: productOfRule(rule), tab: "map", rule })}>
                      {rule.split("#")[1]}
                    </button>
                  );
                })}
              </section>
            )}
            {recordsIn(String(front.decision_ref ?? "")).map((id) => (
              <section key={id}>
                <h2 className="section-title">{t("来自决策", "From the decision")}</h2>
                <button type="button" className={`${link} font-mono text-xs`} onClick={() => navigate({ kind: "record", product, id })}>
                  {id}
                </button>
              </section>
            ))}
            {next.length > 0 && (
              <section>
                <h2 className="section-title">{t("接着做", "Next")}</h2>
                {next.map((id) => (
                  <button key={id} type="button" className={`${link} font-mono text-xs`} onClick={() => navigate({ kind: "task", product, taskId: id })}>
                    {id}
                  </button>
                ))}
              </section>
            )}
          </div>
        }
      />
    </div>
  );
}

function Words({ title, list }: { title: string; list: string[] }) {
  return (
    <section>
      <h2 className="section-title">{title}</h2>
      {list.map((x) => (
        <p key={x}>{x}</p>
      ))}
    </section>
  );
}
