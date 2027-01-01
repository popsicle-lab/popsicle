// Web UI transport: the HTTP API v1 of `popsicle serve` (ADR-038, ADR-040).
// Every former desktop IPC command maps onto an endpoint here, so the pages
// keep calling the same functions.

const TOKEN_KEY = "popsicle.token";
const PROJECT_KEY = "popsicle.project";

/** Read `#token=…&project=…` once (opened by `popsicle ui`), then clear it. */
function bootstrapFromFragment() {
  const hash = window.location.hash.replace(/^#/, "");
  if (!hash) return;
  const params = new URLSearchParams(hash);
  const token = params.get("token");
  if (token) sessionStorage.setItem(TOKEN_KEY, token);
  const project = params.get("project");
  if (project) localStorage.setItem(PROJECT_KEY, project);
  if (token || project) {
    history.replaceState(null, "", window.location.pathname + window.location.search);
  }
}
bootstrapFromFragment();

export function apiToken(): string | null {
  return sessionStorage.getItem(TOKEN_KEY);
}

export function currentProject(): string | null {
  return localStorage.getItem(PROJECT_KEY);
}

export function setCurrentProject(path: string | null) {
  if (path) localStorage.setItem(PROJECT_KEY, path);
  else localStorage.removeItem(PROJECT_KEY);
}

export class ApiError extends Error {
  status: number;
  category: string;
  next: string;
  constructor(status: number, body: Record<string, unknown>) {
    const next = String(body.next ?? "");
    // Some name nothing to do beyond what one is doing already.
    const useful = next && !["retry", "check the request"].includes(next);
    super(String(body.message ?? `HTTP ${status}`) + (useful ? `\n→ ${next}` : ""));
    this.status = status;
    this.category = String(body.category ?? "");
    this.next = next;
  }
}

type Json = Record<string, unknown>;

/** What went wrong and, when the engine says so, what to do about it. */
export function problem(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

// The last answer to each read, to show at once when a page is opened again,
// and reads under way, which are not asked twice.
const answers = new Map<string, { asked: number; answer: unknown }>();
let asked = 0;
const asking = new Map<string, Promise<unknown>>();
const pendingListeners = new Set<(pending: boolean) => void>();
const keyOf = (path: string) => `${currentProject() ?? ""} ${path}`;

export function lastAnswer<T>(path: string | null): T | null {
  return path ? ((answers.get(keyOf(path))?.answer as T | undefined) ?? null) : null;
}

/** Told whether any read is under way. */
export function onPending(listener: (pending: boolean) => void): () => void {
  pendingListeners.add(listener);
  listener(asking.size > 0);
  return () => pendingListeners.delete(listener);
}

export function call<T = Json>(method: string, path: string, body?: unknown): Promise<T> {
  if (method !== "GET") {
    // What is read from here on has to show it.
    return request<T>(method, path, body).finally(() => asking.clear());
  }
  const key = keyOf(path);
  const under = asking.get(key);
  if (under) return under as Promise<T>;
  const told = () => pendingListeners.forEach((l) => l(asking.size > 0));
  const at = ++asked;
  const mine: Promise<T> = request<T>(method, path)
    .then((answer) => {
      // An earlier read can be the last to come back.
      if (at > (answers.get(key)?.asked ?? 0)) answers.set(key, { asked: at, answer });
      return answer;
    })
    .finally(() => {
      if (asking.get(key) === mine) asking.delete(key);
      told();
    });
  asking.set(key, mine);
  told();
  return mine;
}

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  const headers: Record<string, string> = {};
  const token = apiToken();
  if (token) headers.Authorization = `Bearer ${token}`;
  const project = currentProject();
  if (project) headers["Popsicle-Project"] = project;
  if (body !== undefined) headers["Content-Type"] = "application/json";
  const resp = await fetch(path, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const data = (await resp.json().catch(() => ({}))) as Json;
  if (!resp.ok || data.status === "error") throw new ApiError(resp.status, data);
  return data as T;
}

const q = (params: Record<string, string | null | undefined>) => {
  const s = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) if (v) s.set(k, v);
  const out = s.toString();
  return out ? `?${out}` : "";
};
const seg = encodeURIComponent;

async function projectInfo(path: string) {
  const list = await call<{ projects: Json[] }>("GET", "/v1/views/projects");
  const found = list.projects.find((p) => p.path === path);
  if (found) return found;
  const ws = await call<Json>("GET", "/v1/views/workspace");
  return { name: ws.project_name, path: ws.root, last_opened_at: null, is_default: false, is_valid: true };
}

async function registerProject(path: string, init: boolean) {
  try {
    await call("POST", "/v1/projects", { path, init });
  } catch (e) {
    if (!(e instanceof ApiError) || !/already/i.test(e.message)) throw e;
  }
}

async function projectConfigDto() {
  const [{ config }, products, ws] = await Promise.all([
    call<{ config: Json }>("GET", "/v1/project/config"),
    call<{ products: string[] }>("GET", "/v1/products"),
    call<Json>("GET", "/v1/views/workspace"),
  ]);
  const agent = (config.agent ?? {}) as Json;
  const paths = (config.paths ?? {}) as Json;
  const workflow = (config.workflow ?? {}) as Json;
  return {
    language: agent.language,
    products_dir: paths.products_dir,
    default_product: paths.default_product ?? "",
    product_options: products.products,
    workflow_profile: workflow.profile,
    sync_agents_md: workflow.sync_agents_md,
    inject_on_run: workflow.inject_on_run,
    approval_mode: workflow.approval_mode,
    config_path: `${ws.root}/.popsicle/project.yaml`,
  };
}

/** Former IPC command name → HTTP call. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export async function invoke<T = any>(cmd: string, a: any = {}): Promise<T> {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const r = async (): Promise<any> => {
    switch (cmd) {
      case "get_initial_dir":
        return currentProject() ?? (await call<Json>("GET", "/v1/views/workspace")).root;
      case "get_active_project": {
        const path = currentProject();
        return path ? projectInfo(path) : null;
      }
      case "resolve_startup_project": {
        if (a.cliProject) return a.cliProject;
        if (currentProject()) return currentProject();
        try {
          return (await call<Json>("GET", "/v1/views/workspace")).root;
        } catch {
          return null;
        }
      }
      case "workspace_needs_bootstrap_cmd":
        try {
          await registerProject(a.path, false);
          return false;
        } catch (e) {
          if (e instanceof ApiError && /not a popsicle workspace|project\.yaml|init/i.test(e.message)) return true;
          throw e;
        }
      case "open_project_cmd":
        await registerProject(a.path, Boolean(a.confirmBootstrap));
        setCurrentProject(a.path);
        return projectInfo(a.path);
      case "list_registered_projects":
        return call("GET", "/v1/views/projects");
      case "remove_registered_project":
        return call("DELETE", `/v1/projects/${seg(a.name)}`);
      case "pick_project_directory":
        return window.prompt("项目目录的绝对路径 / Absolute path of the project directory") || null;
      case "get_workspace_info":
        return call("GET", "/v1/views/workspace");
      case "list_issues":
        return (await call<{ issues: unknown[] }>("GET", "/v1/views/issues")).issues;
      case "get_issue":
        return call("GET", `/v1/views/issues/${seg(a.key)}`);
      case "create_issue": {
        const created = await call<Json>("POST", "/v1/issues", {
          type: a.issueType,
          title: a.title,
          product: a.productId,
          pipeline: a.pipeline || undefined,
          priority: a.priority || undefined,
          description: a.description || undefined,
          tasks: a.linkedTaskIds ?? [],
          topic: a.topic || undefined,
          after: a.after ?? [],
          proposed_tasks: (a.proposedTasks ?? []).map(([title, journey]: [string, string | null]) => ({ title, journey })),
        });
        return call("GET", `/v1/views/issues/${seg(String(created.key))}`);
      }
      case "get_product_health":
        return call("GET", `/v1/products/${seg(a.product)}/health`);
      case "start_issue":
        return (await call<Json>("POST", `/v1/issues/${seg(a.key)}/start`, {})).run_id;
      case "list_docs_for_run":
        return (await call<{ docs: unknown[] }>("GET", `/v1/views/runs/${seg(a.runId)}/docs`)).docs;
      case "read_doc":
        return call("GET", `/v1/docs/${seg(a.docId)}/content`);
      case "get_pipeline_status":
        return call("GET", `/v1/views/runs/${seg(a.runId)}`);
      case "get_telemetry_run_detail":
        return call("GET", `/v1/telemetry/runs/${seg(a.runId)}`);
      case "complete_stage": {
        const res = await call<Json>(
          "POST",
          `/v1/runs/${seg(a.runId)}/stages/${seg(a.stageName)}/complete`,
          { confirm: Boolean(a.confirm) }
        );
        return { current_stage: res.current_stage, downstream_ready: res.downstream_ready === "true" };
      }
      case "scan_task_graph":
        return call("GET", "/v1/graph/tasks");
      case "list_product_names":
        return (await call<{ products: string[] }>("GET", "/v1/products")).products;
      case "scan_product_task_graph":
        return call("GET", `/v1/graph/tasks${q({ product: a.product })}`);
      case "read_task_content":
        return call("GET", `/v1/files/task${q({ id: a.taskId, product: a.product })}`);
      case "read_intent_file_cmd":
        return call("GET", `/v1/files/intent${q({ product: a.product, file: a.file })}`);
      case "get_issue_guidance":
        return call("GET", `/v1/issues/${seg(a.issueKey)}/guidance`);
      case "get_create_issue_form_options":
        return call("GET", "/v1/issue-form");
      case "get_project_config":
        return projectConfigDto();
      case "save_project_config_cmd": {
        const i = a.input;
        await call("PUT", "/v1/project/config", {
          agent: { language: i.language },
          paths: { products_dir: i.products_dir, default_product: i.default_product },
          workflow: {
            profile: i.workflow_profile,
            sync_agents_md: i.sync_agents_md,
            inject_on_run: i.inject_on_run,
            approval_mode: i.approval_mode,
          },
        });
        return projectConfigDto();
      }
      case "get_project_context_md":
        return call("GET", "/v1/project/context");
      default:
        throw new Error(`unknown command ${cmd}`);
    }
  };
  return r() as Promise<T>;
}

// ---- change feed: one WebSocket for every `useRefresh` subscriber ----

const listeners = new Set<() => void>();
let socket: WebSocket | null = null;
let retry: number | undefined;

function connect() {
  const token = apiToken();
  if (!token || socket) return;
  const proto = window.location.protocol === "https:" ? "wss" : "ws";
  const url = `${proto}://${window.location.host}/v1/ws${q({ token, project: currentProject() })}`;
  socket = new WebSocket(url);
  socket.onmessage = (ev) => {
    try {
      if (JSON.parse(String(ev.data)).type !== "changed") return;
      // Reads under way may have been answered before the change.
      asking.clear();
      listeners.forEach((l) => l());
    } catch {
      /* ignore malformed frames */
    }
  };
  socket.onclose = () => {
    socket = null;
    if (listeners.size > 0) retry = window.setTimeout(connect, 2000);
  };
}

/** Subscribe to state changes; returns the unsubscribe function. */
export function onChange(callback: () => void): () => void {
  listeners.add(callback);
  connect();
  return () => {
    listeners.delete(callback);
    if (listeners.size === 0) {
      window.clearTimeout(retry);
      socket?.close();
      socket = null;
    }
  };
}

/** Reconnect the change feed (after switching projects). */
export function reconnectChanges() {
  socket?.close();
  socket = null;
  if (listeners.size > 0) connect();
}
