// History API routing (ADR-041 D1). The daemon serves index.html for every
// non-/v1 path, so each page has a real URL that survives refresh and sharing.
import { useCallback, useEffect, useState } from "react";

export type ProductTab = "map" | "states" | "traces" | "changes" | "tasks";

export type Page =
  | { kind: "home" }
  | { kind: "runs" }
  | { kind: "pipeline"; runId: string; docId?: string }
  | { kind: "issues"; selectedKey?: string }
  | { kind: "issue"; issueKey: string }
  | { kind: "document"; docId: string }
  | {
      kind: "products";
      product?: string;
      tab?: ProductTab;
      taskId?: string;
      /** `products/<p>/intents/<domain>.intent#<Rule>`. */
      rule?: string;
    }
  | { kind: "task"; taskId: string; product: string; returnTo?: Page }
  | { kind: "intent"; product: string; file: string; block?: string; returnTo?: Page }
  | { kind: "topics"; topic?: string }
  | { kind: "machines" }
  | { kind: "packs" }
  | { kind: "mainline" }
  | { kind: "metrics" }
  | { kind: "decisions" }
  | { kind: "settings" };

const PRODUCT_TABS: ProductTab[] = ["map", "states", "traces", "changes", "tasks"];
const enc = encodeURIComponent;

export function pathFor(p: Page): string {
  switch (p.kind) {
    case "home":
      return "/";
    case "runs":
      return "/runs";
    case "pipeline":
      return `/runs/${enc(p.runId)}${p.docId ? `?doc=${enc(p.docId)}` : ""}`;
    case "issues":
      return p.selectedKey ? `/issues/${enc(p.selectedKey)}` : "/issues";
    case "issue":
      return `/issues/${enc(p.issueKey)}`;
    case "document":
      return `/docs/${enc(p.docId)}`;
    case "products": {
      const q = new URLSearchParams();
      if (p.tab && p.tab !== "map") q.set("tab", p.tab);
      if (p.taskId) q.set("task", p.taskId);
      if (p.rule) q.set("rule", p.rule);
      const qs = q.toString();
      return `/specs${p.product ? `/${enc(p.product)}` : ""}${qs ? `?${qs}` : ""}`;
    }
    case "task":
      return `/specs/${enc(p.product)}/tasks/${enc(p.taskId)}`;
    case "intent":
      return `/specs/${enc(p.product)}/intents/${enc(p.file)}${p.block ? `?block=${enc(p.block)}` : ""}`;
    case "topics":
      return p.topic ? `/topics/${enc(p.topic)}` : "/topics";
    case "machines":
      return "/machines";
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
  const [a, b, c, d] = seg;
  switch (a) {
    case undefined:
      return { kind: "home" };
    case "runs":
      return b ? { kind: "pipeline", runId: b, docId: q.get("doc") ?? undefined } : { kind: "runs" };
    case "issues":
      return b ? { kind: "issues", selectedKey: b } : { kind: "issues" };
    case "docs":
      return b ? { kind: "document", docId: b } : { kind: "home" };
    case "specs":
      if (b && c === "tasks" && d) return { kind: "task", product: b, taskId: d };
      if (b && c === "intents" && d)
        return { kind: "intent", product: b, file: d, block: q.get("block") ?? undefined };
      return {
        kind: "products",
        product: b,
        tab: PRODUCT_TABS.find((t) => t === q.get("tab")) ?? "map",
        taskId: q.get("task") ?? undefined,
        rule: q.get("rule") ?? undefined,
      };
    case "topics":
      return { kind: "topics", topic: b };
    case "machines":
      return { kind: "machines" };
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

/** Current page + `navigate` (push) for the whole app. */
export function useRoute(): [Page, (p: Page) => void] {
  const read = () => parsePath(window.location.pathname, window.location.search);
  const [page, setPage] = useState<Page>(read);
  useEffect(() => {
    const onPop = () => setPage(read());
    window.addEventListener("popstate", onPop);
    return () => window.removeEventListener("popstate", onPop);
  }, []);
  const navigate = useCallback((p: Page) => {
    const path = pathFor(p);
    if (path !== window.location.pathname + window.location.search) {
      window.history.pushState(null, "", path);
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
