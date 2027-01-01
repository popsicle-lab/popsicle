import type { Reason } from "./reason";

/** `GET /v1/products/{id}/map` and `/v1/views/products` (PDR-024). */
export type Shown = "holds" | "held_before" | "violated" | "unproven" | "no_evidence";

export type Counts = Record<Shown, number>;

export interface Clause {
  id: string;
  shown: Shown;
  state: string | null;
  current: boolean;
  kind?: string;
  text?: string;
  else_reject?: boolean;
}

export interface Rule {
  id: string;
  name: string;
  kind: "intent" | "safety" | "theorem";
  file: string;
  line: number | null;
  doc: string | null;
  source: string | null;
  stage: string | null;
  clauses: Clause[];
  examples: { title: string | null; given?: Pair[]; expect?: Pair[] }[];
  tasks: { id: string; title: string }[];
  /** What the acceptance bindings call for it; `null`: none has it. */
  implementation: { binding: string; adapter: string; call: string }[] | null;
  verdict: Shown | null;
  counts: Counts;
}

export interface Pair {
  path: string;
  value: unknown;
}

export interface Promise_ {
  id: string | null;
  name: string;
  kind: string | null;
  rationale: string | null;
  measure: string | null;
  stakeholders: string[] | null;
  rules: string[];
  unknown_rules: string[];
  verdict: Shown | null;
  counts: Counts;
}

export interface Capability {
  name: string | null;
  description: string | null;
  promises: Promise_[];
  verdict: Shown | null;
  counts: Counts;
}

export interface Transition {
  kind: string;
  from: string | null;
  to: string | null;
  operation: string;
  condition: string | null;
  reason: string | null;
  rule: string;
  evidence: Clause[];
}

export interface Lifecycle {
  id: string;
  entity: { name: string };
  field: string;
  states: { name: string; initial: boolean; terminal: boolean; reachable: boolean }[];
  transitions: Transition[];
}

export interface Acceptance {
  run_id: string;
  check: string;
  commit: string;
  dirty: boolean;
  at: string;
  /** Whether it is about what is there now, and why not. */
  current: boolean;
  reasons: Reason[];
}

export interface ProductMap {
  product: string;
  name: string | null;
  summary: string | null;
  tool: string;
  head: { commit: string | null; dirty: boolean };
  missing: { what: string; why: string }[];
  errors: { file: string; error: unknown }[];
  capabilities: Capability[];
  rules: Record<string, Rule>;
  unclassified: string[];
  lifecycles: Lifecycle[];
  evidence: { file: string; acceptance: Acceptance | null }[];
  verdict: Shown | null;
  counts: Counts;
}

export interface ProductSummary {
  product: string;
  /** Why the product cannot be read; then the rest is missing. */
  why?: string;
  name: string | null;
  summary: string | null;
  capabilities: { name: string; description: string | null; verdict: Shown | null; promises: number }[];
  promises: number;
  rules: number;
  unclassified: number;
  verdict: Shown | null;
  counts: Counts;
  current: boolean;
}

/** `cli-ux/topic#StartIssue/open` or `topic.intent#StartIssue` → the rule's id. */
export function ruleIdOf(reference: string, product: string): string {
  const [path, target = ""] = reference.split("#");
  const [first, ...rest] = path.replace(/\.intent$/, "").split("/");
  const [p, domain] = rest.length ? [first, rest.join("/")] : [product, first];
  return `products/${p}/intents/${domain}.intent#${target.split("/")[0]}`;
}

export function productOfRule(id: string): string {
  return id.split("/")[1] ?? "";
}
