import type { Navigate, Page } from "../../app/router";
import { CountsBar, VerdictBadge, VerdictIcon } from "../../components/Verdict";
import { useT } from "../../i18n/t";
import type { Capability, ProductMap, ProductSummary, Promise_, Rule } from "../../lib/productMap";

type At = Extract<Page, { kind: "products" }>;
type Go = (change: Partial<At>) => void;

/** Every product: what it is for and what it can do (PDR-034). */
export function ProductCards({ products, navigate }: { products: ProductSummary[]; navigate: Navigate }) {
  const t = useT();
  if (products.length === 0) return <p className="card empty">{t("还没有产品。在 products/ 下建一个目录，写它的需求。", "No products yet. Make a directory under products/ and write its requirements.")}</p>;
  return (
    <ul className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
      {products.map((p) => {
        const open = () => navigate({ kind: "products", product: p.product });
        return (
          <li key={p.product} className="card flex flex-col gap-3 p-4">
            <div className="flex items-start gap-3">
              <h2 className="min-w-0 flex-1">
                <button type="button" className="text-left text-base font-semibold wrap-anywhere hover:text-primary" onClick={open}>
                  {p.name ?? p.product}
                </button>
                {p.name && <span className="block font-mono text-xs font-normal text-muted-foreground">{p.product}</span>}
              </h2>
              {!p.why && <VerdictBadge shown={p.verdict} current={p.current} />}
            </div>
            {p.why ? (
              <p className="text-sm text-warning wrap-anywhere">{p.why}</p>
            ) : (
              <>
                <p className="text-sm text-muted-foreground">{p.summary ?? t("需求里还没有写产品摘要。", "The requirements have no summary of the product yet.")}</p>
                {p.capabilities.length > 0 && (
                  <ul className="space-y-0.5 text-sm">
                    {p.capabilities.map((c) => (
                      <li key={c.name}>
                        <button type="button" className="flex w-full items-center gap-2 rounded-md py-0.5 text-left hover:text-primary" title={c.description ?? undefined} onClick={() => navigate({ kind: "products", product: p.product, capability: c.name })}>
                          <VerdictIcon shown={c.verdict} />
                          <span className="min-w-0 flex-1 truncate">{c.name}</span>
                          <span className="shrink-0 text-xs text-muted-foreground tabular-nums">{c.promises > 0 ? t(`${c.promises} 条承诺`, `${c.promises} promises`) : t("还没有承诺", "nothing promised")}</span>
                        </button>
                      </li>
                    ))}
                  </ul>
                )}
                <div className="mt-auto space-y-1.5 pt-1">
                  <CountsBar counts={p.counts} />
                  <p className="text-xs text-muted-foreground tabular-nums">
                    {t(`${p.promises} 条承诺 · ${p.rules} 条规则`, `${p.promises} promises · ${p.rules} rules`)}
                    {p.unclassified > 0 && t(` · ${p.unclassified} 条规则没有承诺引用`, ` · ${p.unclassified} rules under no promise`)}
                  </p>
                </div>
              </>
            )}
          </li>
        );
      })}
    </ul>
  );
}

const nameOf = (c: Capability, t: (zh: string, en: string) => string) => c.name ?? t("没有归入能力的承诺", "Promises without a capability");

/** What the product can do, in the order it is declared; what nothing promises comes last. */
export function CapabilityCards({ map, fits, narrowed, go }: { map: ProductMap; fits: (r: Rule) => boolean; narrowed: boolean; go: Go }) {
  const t = useT();
  const keeps = (p: Promise_) => !narrowed || p.rules.some((id) => fits(map.rules[id]));
  const groups = map.capabilities.map((c) => ({ c, promises: c.promises.filter(keeps) })).filter((g) => !narrowed || g.promises.length > 0);
  const loose = map.unclassified.map((id) => map.rules[id]).filter(fits);
  return (
    <div className="space-y-4">
      {!map.name && !narrowed && (
        <p className="card p-4 text-sm text-muted-foreground">
          {t("需求里还没有产品声明，所以看不到名字、摘要和能力的说明。在一个 .intent 文件里写：", "The requirements do not declare the product, so its name, summary and what its capabilities are for are missing. Write in one .intent file:")}{" "}
          <code className="text-xs">{'product "…" { summary: "…" capability "…": "…" }'}</code>
        </p>
      )}
      <ul className="grid items-start gap-4 md:grid-cols-2 2xl:grid-cols-3">
        {groups.map(({ c, promises }) => (
          <li key={c.name ?? "-"} className="card space-y-3 p-4">
            <header className="space-y-1">
              <div className="flex items-start gap-3">
                <h2 className="min-w-0 flex-1 text-base font-semibold">
                  <button type="button" className="text-left hover:text-primary" onClick={() => go({ capability: c.name ?? "-" })}>
                    {nameOf(c, t)}
                  </button>
                </h2>
                {c.promises.length > 0 && <VerdictBadge shown={c.verdict} />}
              </div>
              {c.description && <p className="text-sm text-muted-foreground">{c.description}</p>}
            </header>
            {promises.length > 0 ? (
              <ul className="space-y-1">
                {promises.map((p) => (
                  <li key={p.name}>
                    <button type="button" className="flex w-full items-start gap-2 text-left text-sm hover:text-primary" onClick={() => go({ promise: p.name })}>
                      <span className="pt-0.5">
                        <VerdictIcon shown={p.verdict} />
                      </span>
                      <span className="min-w-0 flex-1">{p.name}</span>
                      <span className="shrink-0 pt-0.5 text-xs text-muted-foreground tabular-nums">{t(`${new Set(p.rules).size} 条规则`, `${new Set(p.rules).size} rules`)}</span>
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="text-sm text-muted-foreground">{t("还没有承诺。", "Nothing is promised yet.")}</p>
            )}
            {c.promises.length > 0 && <CountsBar counts={c.counts} />}
          </li>
        ))}
        {loose.length > 0 && (
          <li className="card space-y-3 p-4">
            <header>
              <h2 className="text-base font-semibold">{t("没有承诺引用的规则", "Rules under no promise")}</h2>
              <p className="text-sm text-muted-foreground">{t("没有哪个承诺说明它们为什么要有。", "No promise says what they are for.")}</p>
            </header>
            <ul className="space-y-1">
              {loose.map((r) => (
                <li key={r.id}>
                  <button type="button" className="flex w-full items-start gap-2 text-left text-sm hover:text-primary" onClick={() => go({ rule: r.id })}>
                    <span className="pt-0.5">
                      <VerdictIcon shown={r.verdict} />
                    </span>
                    <span className="min-w-0 flex-1">{r.doc ?? <span className="font-mono text-xs">{r.name}</span>}</span>
                  </button>
                </li>
              ))}
            </ul>
          </li>
        )}
      </ul>
      {groups.length === 0 && loose.length === 0 && <p className="card empty">{t("没有符合的承诺或规则。换个词，或清掉结论筛选。", "No promise or rule matches. Try another word or any verdict.")}</p>}
    </div>
  );
}

/** One capability in the reader: each promise with what it rests on. */
export function CapabilityView({ capability: c, map, go }: { capability: Capability; map: ProductMap; go: Go }) {
  const t = useT();
  return (
    <article className="card space-y-5 p-5">
      <header className="space-y-2">
        <div className="flex items-start gap-3">
          <h2 className="min-w-0 flex-1 text-lg font-semibold">{nameOf(c, t)}</h2>
          {c.promises.length > 0 && <VerdictBadge shown={c.verdict} />}
        </div>
        {c.description && <p className="max-w-[78ch] text-sm text-muted-foreground">{c.description}</p>}
        <CountsBar counts={c.counts} />
      </header>
      {c.promises.length === 0 && <p className="text-sm text-muted-foreground">{t("声明了这个能力，还没有承诺。", "The capability is declared; nothing is promised for it yet.")}</p>}
      {c.promises.map((p) => (
        <section key={p.name} className="space-y-1.5 border-t pt-4">
          <div className="flex items-start gap-3">
            <h3 className="min-w-0 flex-1 text-base font-semibold">
              <button type="button" className="text-left hover:text-primary" onClick={() => go({ promise: p.name, capability: undefined })}>
                {p.name}
              </button>
            </h3>
            <VerdictBadge shown={p.verdict} />
          </div>
          {p.measure && <p className="max-w-[78ch] text-sm text-muted-foreground">{p.measure}</p>}
          <ul>
            {[...new Set(p.rules)].map((id) => map.rules[id]).map((r) => (
              <li key={r.id}>
                <button type="button" className="flex w-full items-start gap-2 py-0.5 text-left text-sm hover:text-primary" onClick={() => go({ rule: r.id, capability: undefined })}>
                  <span className="pt-0.5">
                    <VerdictIcon shown={r.verdict} />
                  </span>
                  <span className="min-w-0 flex-1">{r.doc ?? r.name}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </article>
  );
}
