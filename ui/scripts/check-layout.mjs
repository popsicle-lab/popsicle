// The shell and the split layouts (ADR-018, ADR-041) as the pages render them. Used by golden-003 to 005 of
// cli-ux-ui-modern: check-layout.mjs shell | issues | runs-and-products
import { strict as assert } from "node:assert";
import { withPages } from "./render.mjs";

const COUNTS = { holds: 1, held_before: 0, violated: 0, unproven: 0, no_evidence: 0 };
const issue = (key, title) => ({
  key, title, issue_type: "technical", priority: "medium", status: "open", product_id: "shop", pipeline: "one", description: `All about ${title}`, task_links: [],
  topic: null, depends_on: [], column: "ready", waits_for: [], active_run_id: null, run_ids: [],
});
const ISSUES = { "/v1/views/issues": { issues: [issue("PROJ-1", "By card"), issue("PROJ-2", "Ship it")] } };
const RUN = {
  id: "R1", pipeline_name: "one", issue_key: "PROJ-1", run_status: "active", current_stage: "verify",
  stages: ["implement", "verify"].map((name, i) => ({
    name, state: i ? "ready" : "completed", skills: [], description: "", depends_on: [], requires_approval: false,
    documents: i ? [] : [{ id: "doc-1", doc_type: "note", title: "What was done", status: "active" }],
  })),
};
const rule = (name) => ({
  id: `o.intent#${name}`, name, kind: "intent", file: "products/shop/intents/o.intent", line: 3, doc: `${name} an order`, source: null, stage: null,
  clauses: [{ id: `${name}/done`, shown: "holds", state: "passed", current: true, kind: "ensure", text: "o.done" }], examples: [], tasks: [], implementation: null, verdict: "holds", counts: COUNTS,
});
const promise = { id: null, name: "Orders arrive", kind: null, rationale: null, measure: null, stakeholders: null, rules: ["o.intent#Pay", "o.intent#Ship"], unknown_rules: [], verdict: "holds", counts: COUNTS };
const MAP = {
  product: "shop", name: "Shop", summary: null, tool: "intent", head: { commit: "abc", dirty: false }, missing: [], errors: [], unclassified: [], lifecycles: [], evidence: [],
  rules: { "o.intent#Pay": rule("Pay"), "o.intent#Ship": rule("Ship") }, capabilities: [{ name: "Orders", description: null, promises: [promise], verdict: "holds", counts: COUNTS }], verdict: "holds", counts: COUNTS,
};
/** Both columns stand in one grid, next to each other on a wide window. */
const beside = (html, first, second, columns, what) => {
  const grid = [...html.matchAll(/class="([^"]*)"/g)].find(([, c]) => c.split(" ").includes("grid") && c.split(" ").includes(columns));
  assert(grid, `${what}: no two columns`);
  const at = grid.index;
  const [a, b] = [html.indexOf(first, at), html.indexOf(second, at)];
  assert(a >= 0 && b > a, `${what}: ${first} and ${second} are not both in them`);
};

const CHECKS = {
  async shell({ load, show }) {
    const { parsePath, pathFor } = await load("/src/app/router.ts");
    for (const page of [{ kind: "home" }, { kind: "issues", selectedKey: "PROJ-1" }, { kind: "pipeline", runId: "R1", docId: "doc-1" }, { kind: "products", product: "shop", tab: "map", rule: "o.intent#Pay" }]) {
      const [path, search = ""] = pathFor(page).split("?");
      const back = JSON.parse(JSON.stringify(parsePath(path, search)));
      assert.deepEqual(back, page, `${path} does not lead back to the page`);
    }
    // While its data is under way a page says so; it does not look empty.
    const pages = {
      Issues: [(await load("/src/pages/issues/Issues.tsx")).Issues, { page: { kind: "issues" }, onCreateIssue() {} }],
      "a run": [(await load("/src/pages/RunDetail.tsx")).RunDetail, { runId: "R1", onApprove() {} }],
      Products: [(await load("/src/pages/specs/Product.tsx")).Products, { page: { kind: "products" } }],
      "a task": [(await load("/src/pages/specs/TaskPage.tsx")).TaskPage, { product: "shop", taskId: "T-1" }],
    };
    for (const [name, [page, props]] of Object.entries(pages)) assert(/role="status" aria-label="Loading"/.test(await show(page, props, {})), `${name}: loading is not said`);
    return "addresses lead back to their pages, loading is said";
  },
  async issues({ load, show }) {
    const { Issues } = await load("/src/pages/issues/Issues.tsx");
    const page = (selectedKey) => show(Issues, { page: { kind: "issues", selectedKey }, onCreateIssue() {} }, ISSUES);
    const list = await page();
    assert(list.includes("By card") && list.includes("Ship it") && !list.includes("All about"), "the list alone");
    const open = await page("PROJ-1");
    beside(open, "Ship it", "All about By card", "grid-cols-[minmax(0,1fr)_26rem]", "an open issue");
    assert(open.includes('<aside aria-label="PROJ-1"') && !open.includes("All about Ship it"), "another issue is open");
    return "an issue opens beside the list";
  },
  async "runs-and-products"({ load, show }) {
    const { RunDetail } = await load("/src/pages/RunDetail.tsx");
    const data = { "/v1/views/runs/R1": RUN, "/v1/views/inbox": { items: [] } };
    const run = await show(RunDetail, { runId: "R1", onApprove() {} }, data);
    assert(run.indexOf(">implement<") >= 0 && run.indexOf(">verify<") > run.indexOf(">implement<"), "the stages of a run, in order");
    assert(!run.includes("<aside"), "no document was asked for");
    const text = { id: "doc-1", doc_type: "note", title: "What was done", status: "active", body: "---\nid: doc-1\n---\n\nIt ships.\n", check_passed: true };
    const open = await show(RunDetail, { runId: "R1", docId: "doc-1", onApprove() {} }, { ...data, "/v1/docs/doc-1/content": text });
    beside(open, ">verify<", "It ships.", "grid-cols-[minmax(0,1fr)_minmax(24rem,44%)]", "a document of a run");

    const { Products } = await load("/src/pages/specs/Product.tsx");
    const at = { kind: "products", product: "shop", tab: "map", rule: "o.intent#Pay" };
    const picked = await show(Products, { page: at }, { "/v1/products/shop/map": { map: MAP }, "/v1/products/shop/traces": { traces: { searches: [], replays: [] } } });
    beside(picked, "Orders arrive", "Pay/done".split("/")[1], "lg:grid-cols-[19rem_minmax(0,1fr)]", "a rule of a product");
    assert(picked.includes("Pay an order") && picked.includes(">Ship<"), "the rule, and the others beside it");
    return "a document opens beside the stages, a rule beside the outline";
  },
};

const check = CHECKS[process.argv[2]];
assert(check, `one of: ${Object.keys(CHECKS).join(", ")}`);
await withPages(async (pages) => console.log(`${process.argv[2]}: ${await check(pages)}`));
