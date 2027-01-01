// The pages of the workflow (ADR-022, ADR-023) rendered with answers of the API: what has to be seen is looked for in
// the page itself, not in the name of the file it comes from. Used by golden-005 of cli-ux-roadmap-workflow.
import { strict as assert } from "node:assert";
import { fileURLToPath } from "node:url";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

const store = () => {
  const kept = new Map();
  return { getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => kept.set(k, v), removeItem: (k) => kept.delete(k) };
};
const answers = new Map();
globalThis.sessionStorage = store();
globalThis.localStorage = store();
globalThis.window = {
  location: { hash: "", pathname: "/", search: "", host: "test", protocol: "http:" },
  matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {} }),
  addEventListener() {},
  removeEventListener() {},
};
globalThis.document = { documentElement: { classList: { contains: () => false, toggle() {} }, dataset: {}, style: {} } };
globalThis.fetch = async (path) => {
  assert(answers.has(path), `${path} was not expected`);
  return { ok: true, status: 200, json: async () => answers.get(path) };
};

const server = await createServer({
  root: fileURLToPath(new URL("..", import.meta.url)),
  server: { middlewareMode: true, ws: false },
  appType: "custom",
  logLevel: "error",
  optimizeDeps: { noDiscovery: true },
});

try {
  const load = (path) => server.ssrLoadModule(path);
  const { call } = await load("/src/lib/api.ts");
  const { LocaleProvider } = await load("/src/i18n/LocaleContext.tsx");
  const { Products } = await load("/src/pages/specs/Product.tsx");
  const { TaskPage } = await load("/src/pages/specs/TaskPage.tsx");
  const { Issues } = await load("/src/pages/issues/Issues.tsx");

  /** A page as it is once its data is there, as text with the marks of its elements. */
  const show = async (page, props, data, locale = "en") => {
    for (const [path, answer] of Object.entries(data)) {
      answers.set(path, answer);
      await call("GET", path);
    }
    return renderToStaticMarkup(createElement(LocaleProvider, { locale }, createElement(page, { navigate() {}, ...props })));
  };
  const count = (html, what) => html.split(what).length - 1;

  // P2: the state of a product's documents, on the tab of its tasks.
  const healthy = {
    product: "shop", task_count: 41, rule_count: 52, journey_stages: ["daily-ops"], unverified_tasks: 0, broken_refs: 0,
    unresolved_intents: [], has_product_md: true, has_architecture_md: true, health: "good", hints: [],
  };
  const task = { task_id: "T-SH-0001", title: "Pay", journey_stage: "daily-ops", related_next_tasks: [], related_intents: [] };
  const tasks = (health, locale) =>
    show(Products, { page: { kind: "products", product: "shop", tab: "tasks" } }, { "/v1/graph/tasks?product=shop": { nodes: [task] }, "/v1/products/shop/health": { ...healthy, ...health } }, locale);
  const words = { good: ["good", "良好"], warn: ["needs work", "有欠账"], critical: ["serious", "有严重问题"] };
  for (const [level, [en, zh]] of Object.entries(words)) {
    for (const has_architecture_md of [true, false]) {
      const html = await tasks({ health: level, has_architecture_md });
      const others = Object.values(words).map(([w]) => w).filter((w) => w !== en);
      assert(html.includes(`>${en}<`), `${level} is not said`);
      assert(others.every((w) => !html.includes(`>${w}<`)), `${level}: another level is said, too`);
      assert.equal(count(html, "ARCHITECTURE.md missing"), has_architecture_md ? 0 : 1, `${level}: ARCHITECTURE.md`);
      assert(!html.includes("PRODUCT.md missing"), "PRODUCT.md is there");
      assert((await tasks({ health: level, has_architecture_md }, "zh-CN")).includes(`>${zh}<`), `${level} in Chinese`);
    }
  }
  const html = await tasks({ health: "critical", unverified_tasks: 63, broken_refs: 70, unresolved_intents: ["a#B", "a#C"], has_product_md: false, hints: ["tasks refer to rules that do not exist: a#B, a#C", "PRODUCT.md missing"] });
  for (const seen of [">41<", ">52<", ">63<", ">72<", "tasks refer to rules that do not exist: a#B, a#C", "Daily ops", "T-SH-0001"]) assert(html.includes(seen), `the health of a product lacks ${seen}`);
  assert.equal(count(html, "PRODUCT.md missing"), 1, "a missing PRODUCT.md is said once");

  // P5: a diagram in the text of a task is drawn, not printed.
  const body = "# Pay\n\n```mermaid\ngraph TD; A-->B\n```\n\n```sh\npopsicle next\n```\n";
  const path = "/v1/files/task?id=T-SH-0001&product=shop";
  const read = await show(TaskPage, { product: "shop", taskId: "T-SH-0001" }, { [path]: { task_id: "T-SH-0001", title: "Pay", body, frontmatter: {}, file_path: "x.md" } });
  assert(read.includes("language-sh"), "the text of the task is not shown");
  assert(!read.includes("language-mermaid"), "a diagram is printed as code");

  // P6: an issue names its tasks, and is found by them.
  const link = (task_id, proposed_title) => ({ role: task_id ? "linked" : "proposed", task_id, proposed_title, journey_stage: null, source: "cli" });
  const issue = (key, title, task_links) => ({
    key, title, issue_type: "technical", priority: "medium", status: "open", product_id: "shop", pipeline: "one", description: "", task_links,
    topic: null, depends_on: [], column: "ready", waits_for: [], active_run_id: null, run_ids: [],
  });
  const all = { issues: [issue("PROJ-1", "By card", [link("T-SH-0001", null), link(null, "Pay by phone")]), issue("PROJ-2", "Ship it", [link("T-SH-0002", null)])] };
  const issues = (page) => show(Issues, { page: { kind: "issues", ...page }, onCreateIssue() {} }, { "/v1/views/issues": all });
  const found = await issues({ find: "t-sh-0001" });
  assert(found.includes("By card") && !found.includes("Ship it"), "an issue is not found by its task, or another one is");
  const opened = await issues({ selectedKey: "PROJ-1" });
  for (const seen of ["T-SH-0001", "Pay by phone"]) assert(opened.includes(seen), `the issue does not name ${seen}`);
  assert(!opened.includes("T-SH-0002"), "the issue names the task of another one");
  console.log("workflow UI: health of a product, diagrams in tasks, tasks of an issue");
} finally {
  await server.close();
}
