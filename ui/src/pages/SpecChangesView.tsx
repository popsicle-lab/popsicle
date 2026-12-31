import { useState } from "react";
import { Loading } from "../components/Loading";
import type { Page } from "../app/router";
import { VerdictBadge } from "../components/Verdict";
import { useLoad } from "../hooks/useLoad";
import { useT } from "../i18n/t";
import type { Shown } from "../lib/productMap";

interface Change {
  name: string;
  file: string;
  text: string;
  goals: string[];
  evidence: { id: string; verdict: Shown | null; current: boolean } | null;
}

interface Changes {
  base: string;
  head?: string;
  tool: string;
  groups: Record<string, Change[]>;
}

/** Who a change of the requirements affects, group by group. */
export function SpecChangesView({ product, setPage }: { product: string; setPage: (p: Page) => void }) {
  const t = useT();
  const [typed, setTyped] = useState("");
  const [base, setBase] = useState("");
  const { data, error } = useLoad<Changes>(`/v1/products/${encodeURIComponent(product)}/changes${base ? `?base=${encodeURIComponent(base)}` : ""}`);
  const groups: { key: string; title: string; hint: string; color: string }[] = [
    { key: "refuses", title: t("可能拒绝旧调用方", "May refuse existing callers"), hint: t("前提变严了", "stricter preconditions"), color: "var(--accent-red)" },
    { key: "weaker", title: t("承诺减弱或删除", "Promises less"), hint: t("依赖它的人会受影响", "whoever relies on it is affected"), color: "var(--accent-red)" },
    { key: "undetermined", title: t("不确定，要人判断", "Undetermined: for a person to judge"), hint: "", color: "var(--accent-yellow)" },
    { key: "stronger", title: t("承诺增强或新增", "Promises more"), hint: "", color: "var(--accent-green)" },
    { key: "accepts", title: t("接受更多调用", "Accepts more"), hint: "", color: "var(--accent-green)" },
    { key: "reworded", title: t("只换了写法", "Reworded only"), hint: "", color: "var(--text-muted)" },
    { key: "other", title: t("其他声明", "Other declarations"), hint: "", color: "var(--text-muted)" },
  ];
  const present = groups.filter((g) => data?.groups[g.key]?.length);
  return (
    <div className="space-y-3">
      <form
        className="flex flex-wrap items-center gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          setBase(typed.trim());
        }}
      >
        <label className="text-[12.5px] text-[var(--text-secondary)]" htmlFor="base">
          {t("和哪个提交比", "Compare with")}
        </label>
        <input id="base" className="input max-w-64" value={typed} placeholder={t("默认：主线分叉点", "default: where the branch left the main line")} onChange={(e) => setTyped(e.target.value)} />
        <button type="submit" className="btn btn-secondary">
          {t("比较", "Compare")}
        </button>
      </form>
      {error && <div className="error-box">{error}</div>}
      {!data && !error && <div className="card"><Loading /></div>}
      {data && (
        <p className="text-[12px] text-[var(--text-muted)]">
          <span className="font-mono">{data.base.slice(0, 10)}</span> → {data.head ? <span className="font-mono">{data.head.slice(0, 10)}</span> : t("当前工作区", "working tree")} · {data.tool}
        </p>
      )}
      {data && present.length === 0 && <div className="card empty">{t("规格没有变化。", "The requirements did not change.")}</div>}
      {data &&
        present.map((g) => (
          <section key={g.key} className="card p-4">
            <h3 className="text-[14px] font-semibold" style={{ color: g.color }}>
              {g.title} <span className="text-[12px] font-normal text-[var(--text-muted)]">{data.groups[g.key].length}{g.hint && ` · ${g.hint}`}</span>
            </h3>
            <ul className="divide-y divide-[var(--border)]">
              {data.groups[g.key].map((c, i) => (
                <li key={`${c.name}-${i}`} className="flex items-start gap-3 py-2">
                  <div className="min-w-0 flex-1 text-[13px]">
                    {c.evidence ? (
                      <button type="button" className="font-mono text-[12.5px] underline" onClick={() => c.evidence && setPage({ kind: "products", product, tab: "map", rule: c.evidence.id })}>
                        {c.name}
                      </button>
                    ) : (
                      <span className="font-mono text-[12.5px]">{c.name}</span>
                    )}
                    <p className="break-words text-[12.5px] text-[var(--text-secondary)]">{c.text.replaceAll("`", "")}</p>
                    {c.goals.length > 0 && <p className="text-[12px] text-[var(--text-muted)]">{t("影响的承诺：", "Promises affected: ")}{c.goals.join("；")}</p>}
                  </div>
                  {c.evidence && <VerdictBadge shown={c.evidence.verdict} current={c.evidence.current} />}
                </li>
              ))}
            </ul>
          </section>
        ))}
    </div>
  );
}
