// History API routing (ADR-041 D1). The daemon serves index.html for every
// non-/v1 path, so each page has a real URL that survives refresh and sharing.
import { useCallback, useEffect, useState } from "react";

export type ProductTab = "map" | "records" | "states" | "traces" | "changes" | "tasks";

export type Page =
  | { kind: "home" }
  | { kind: "runs" }
  | { kind: "pipeline"; runId: string; docId?: string }
  | {
      kind: "issues";
      selectedKey?: string;
      view?: "board";
      group?: string;
      sort?: string;
      state?: string;
      find?: string;
      type?: string;
      product?: string;
    }
  | { kind: "issue"; issueKey: string }
  | { kind: "document"; docId: string }
  | {
      kind: "products";
      product?: string;
      tab?: ProductTab;
      /** `products/<p>/intents/<domain>.intent#<Rule>`. */
      rule?: string;
      /** A promise, by its words. */
      promise?: string;
      /** A capability by its name; `-`: the promises of none. */
      capability?: string;
      /** What the list of rules is narrowed to. */
      find?: string;
      verdict?: string;
      /** Cards, unless said otherwise. */
      view?: "tree" | "table";
    }
  | { kind: "record"; product: string; id: string }
  | { kind: "task"; taskId: string; product: string; returnTo?: Page }
  | { kind: "intent"; product: string; file: string; block?: string; returnTo?: Page }
  | { kind: "topics"; topic?: string }
  | { kind: "machines"; tab?: "queue"; machine?: string; job?: string; state?: string; project?: string; on?: string }
  | { kind: "packs" }
  | { kind: "mainline" }
  | { kind: "metrics" }
  | { kind: "decisions" }
  | { kind: "settings" };

const PRODUCT_TABS: ProductTab[] = ["map", "records", "states", "traces", "changes", "tasks"];
const enc = encodeURIComponent;

function query(values: Record<string, string | undefined>): string {
  const q = new URLSearchParams(Object.entries(values).filter((e): e is [string, string] => !!e[1])).toString();
  return q && `?${q}`;
}

export function pathFor(p: Page): string {
  switch (p.kind) {
    case "home":
      return "/";
    case "runs":
      return "/runs";
    case "pipeline":
      return `/runs/${enc(p.runId)}${p.docId ? `?doc=${enc(p.docId)}` : ""}`;
    case "issues":
      return `/issues${p.selectedKey ? `/${enc(p.selectedKey)}` : ""}${query({ view: p.view, group: p.group, sort: p.sort, state: p.state, find: p.find, type: p.type, product: p.product })}`;
    case "issue":
      return `/issues/${enc(p.issueKey)}`;
    case "document":
      return `/docs/${enc(p.docId)}`;
    case "products":
      return `/specs${p.product ? `/${enc(p.product)}` : ""}${query({ tab: p.tab === "map" ? undefined : p.tab, rule: p.rule, promise: p.promise, capability: p.capability, find: p.find, verdict: p.verdict, view: p.view })}`;
    case "record":
      return `/specs/${enc(p.product || "_")}/decisions/${enc(p.id)}`;
    case "task":
      return `/specs/${enc(p.product)}/tasks/${enc(p.taskId)}`;
    case "intent":
      return `/specs/${enc(p.product)}/intents/${enc(p.file)}${p.block ? `?block=${enc(p.block)}` : ""}`;
    case "topics":
      return p.topic ? `/topics/${enc(p.topic)}` : "/topics";
    case "machines":
      return `/machines${query({ tab: p.tab, machine: p.machine, job: p.job, state: p.state, project: p.project, on: p.on })}`;
    case "packs":
      return "/packs";
    case "mainline":
      return "/mainline";
    case "metrics":
      return "/metrics";
    case "decisions":
      return "/decisions";
    case "settings":
      return "/settings";
  }
}

export function parsePath(pathname: string, search: string): Page {
  const seg = pathname.split("/").filter(Boolean).map(decodeURIComponent);
  const q = new URLSearchParams(search);
  const said = (key: string) => q.get(key) ?? undefined;
  const [a, b, c, d] = seg;
  switch (a) {
    case undefined:
      return { kind: "home" };
    case "runs":
      return b ? { kind: "pipeline", runId: b, docId: q.get("doc") ?? undefined } : { kind: "runs" };
    case "issues":
      return {
        kind: "issues",
        selectedKey: b,
        view: q.get("view") === "board" ? "board" : undefined,
        group: said("group"),
        sort: said("sort"),
        state: said("state"),
        find: said("find"),
        type: said("type"),
        product: said("product"),
      };
    case "docs":
      return b ? { kind: "document", docId: b } : { kind: "home" };
    case "specs":
      if (b && c === "decisions" && d) return { kind: "record", product: b === "_" ? "" : b, id: d };
      if (b && c === "tasks" && d) return { kind: "task", product: b, taskId: d };
      if (b && c === "intents" && d)
        return { kind: "intent", product: b, file: d, block: q.get("block") ?? undefined };
      return {
        kind: "products",
        product: b,
        tab: PRODUCT_TABS.find((t) => t === q.get("tab")) ?? "map",
        rule: said("rule"),
        promise: said("promise"),
        capability: said("capability"),
        find: said("find"),
        verdict: said("verdict"),
        view: (["tree", "table"] as const).find((v) => v === q.get("view")),
      };
    case "topics":
      return { kind: "topics", topic: b };
    case "machines":
      return { kind: "machines", tab: q.get("tab") === "queue" ? "queue" : undefined, machine: said("machine"), job: said("job"), state: said("state"), project: said("project"), on: said("on") };
    case "packs":
      return { kind: "packs" };
    case "mainline":
      return { kind: "mainline" };
    case "metrics":
      return { kind: "metrics" };
    case "decisions":
      return { kind: "decisions" };
    case "settings":
      return { kind: "settings" };
    default:
      return { kind: "home" };
  }
}

/** Go to a page; `replace`: the same page seen differently (a filter), not a step to go back to. */
export type Navigate = (p: Page, replace?: boolean) => void;

/** Current page + `navigate` for the whole app. */
export function useRoute(): [Page, Navigate] {
  const read = () => parsePath(window.location.pathname, window.location.search);
  const [page, setPage] = useState<Page>(read);
  useEffect(() => {
    const onPop = () => setPage(read());
    window.addEventListener("popstate", onPop);
    return () => window.removeEventListener("popstate", onPop);
  }, []);
  const navigate = useCallback<Navigate>((p, replace) => {
    const path = pathFor(p);
    if (path !== window.location.pathname + window.location.search) {
      window.history[replace ? "replaceState" : "pushState"](null, "", path);
    }
    setPage(p);
    window.scrollTo({ top: 0 });
  }, []);
  return [page, navigate];
}

/** Which top-level nav entry a page belongs to. */
export function section(p: Page): "home" | "runs" | "issues" | "topics" | "specs" | "machines" | "packs" | "mainline" | "decisions" | "metrics" | "settings" {
  switch (p.kind) {
    case "home":
      return "home";
    case "runs":
    case "pipeline":
    case "document":
      return "runs";
    case "issues":
    case "issue":
      return "issues";
    case "products":
    case "record":
    case "task":
    case "intent":
      return "specs";
    case "topics":
    case "machines":
    case "packs":
    case "mainline":
    case "metrics":
    case "decisions":
    case "settings":
      return p.kind;
  }
}

export function backLabel(returnTo: Page | undefined, t: (zh: string, en: string) => string): string {
  const key = returnTo?.kind === "issue" ? returnTo.issueKey : returnTo?.kind === "issues" ? returnTo.selectedKey : undefined;
  return key ? t(`回到 ${key}`, `Back to ${key}`) : t("回到产品", "Back to the product");
}
