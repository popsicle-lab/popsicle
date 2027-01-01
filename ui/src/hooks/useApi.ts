import { call, invoke, onChange, reconnectChanges, setCurrentProject } from "../lib/api";
import { useCallback, useEffect, useRef, useState } from "react";

export interface WorkspaceInfo {
  root: string;
  project_name: string;
  storage_backend: string;
  binary_match: boolean;
  /** The host, for a workspace shared by a team. */
  team?: { url: string; latency_ms: number | null } | null;
  executable_path: string;
  cli_version: string;
}

export interface ProjectInfo {
  name: string;
  path: string;
  last_opened_at: number | null;
  is_default: boolean;
  is_valid: boolean;
}

export interface ProjectsList {
  projects: ProjectInfo[];
  default_path: string | null;
  global_config_path: string;
}

export type ApprovalMode = "manual" | "auto" | "delegate-dangerous";

export interface ProjectConfigDto {
  language: string;
  products_dir: string;
  default_product: string;
  product_options: string[];
  workflow_profile: string;
  sync_agents_md: boolean;
  inject_on_run: boolean;
  approval_mode: ApprovalMode;
  config_path: string;
}

export interface TaskOption {
  task_id: string;
  title: string;
  journey_stage: string;
}

export interface CreateIssueFormOptions {
  default_product: string;
  product_options: string[];
  pipeline_options: string[];
  default_pipeline_by_type: Record<string, string>;
  workflow_profile: string;
  task_options: TaskOption[];
}

export interface SaveProjectConfigInput {
  language: string;
  products_dir: string;
  default_product: string;
  workflow_profile: string;
  sync_agents_md: boolean;
  inject_on_run: boolean;
  approval_mode: ApprovalMode;
}

const DANGEROUS_STAGES = new Set(["cutover", "living-docs"]);

/** Mirrors `project_config::stage_needs_explicit_confirm` for UI gating. */
export function stageNeedsExplicitConfirm(
  mode: ApprovalMode,
  stageName: string,
  requiresApproval: boolean
): boolean {
  if (!requiresApproval) return false;
  if (mode === "auto") return false;
  if (mode === "delegate-dangerous") return DANGEROUS_STAGES.has(stageName);
  return true;
}

export interface IssueTaskLink {
  role: string;
  task_id: string | null;
  proposed_title: string | null;
  journey_stage: string | null;
  source: string;
}

export type BoardColumn = "ready" | "waiting" | "under_way" | "awaiting_joint" | "needs_person" | "done";

export interface IssueInfo {
  key: string;
  title: string;
  issue_type: string;
  priority: string;
  status: string;
  product_id: string;
  pipeline: string | null;
  description: string;
  task_links: IssueTaskLink[];
  /** The open topic it belongs to. */
  topic: { id: string; title: string } | null;
  depends_on: string[];
  /** Where it is on the board; only in the list of all. */
  column?: BoardColumn;
  waits_for?: string[];
  active_run_id: string | null;
  run_ids: string[];
}

export interface ProductHealthReport {
  product: string;
  task_count: number;
  rule_count: number | null;
  journey_stages: string[];
  unverified_tasks: number;
  broken_refs: number;
  unresolved_intents: string[];
  has_product_md: boolean;
  has_architecture_md: boolean;
  health: string;
  hints: string[];
}

export interface DocInfo {
  id: string;
  doc_type: string;
  title: string;
  status: string;
  file_path: string;
}

export interface DocFull extends DocInfo {
  body: string;
  check_passed: boolean;
}

export interface CheckRecord {
  stage: string;
  check: string;
  status: string;
  command?: string;
  exit_code?: number;
  started_at: number;
  finished_at: number;
  commit?: string;
  dirty?: boolean;
  evidence?: string;
  /** Executed results taken over instead of running the check (PDR-015). */
  reused_from?: { run_id: string; stage: string }[];
  /** The workflow run that executed it (PDR-025). */
  external?: { url: string; run_id: number; queued_secs: number; run_secs: number };
  detail?: string;
  /** What its acceptance reports came to (PDR-018). */
  acceptance?: Partial<Record<"unexercised" | "no_evidence" | "unknown" | "manual" | "blocked" | "skipped", number | null>> | null;
}

/** Clauses a passed check has no proof of: the project's policy let it through. */
export const unprovenOf = (c: CheckRecord): number =>
  (["unexercised", "no_evidence", "unknown", "manual", "blocked", "skipped"] as const).reduce((n, k) => n + (c.acceptance?.[k] ?? 0), 0);

export interface StageStatusInfo {
  name: string;
  state: string;
  skills: string[];
  description: string;
  depends_on: string[];
  documents: DocInfo[];
  requires_approval: boolean;
  promotes?: boolean;
  checks?: CheckRecord[];
  gates?: string[];
  claimed_by?: string | null;
  claimed_by_label?: string | null;
  lease_expires_at?: string | null;
}

export interface PipelineStatusFull {
  id: string;
  pipeline_name: string;
  issue_key: string;
  run_status: string;
  current_stage: string;
  worktree_path?: string | null;
  branch?: string | null;
  base_sha?: string | null;
  stages: StageStatusInfo[];
}

export interface InboxItem {
  kind: "approval" | "gate_failed" | "rebase_required" | "claim_expired" | "decision";
  issue_key: string;
  title: string;
  run_id: string;
  stage: string;
  detail: string;
}

export interface LocalRoot {
  path: string;
  name: string;
  kind: "checkout" | "worktree";
  exists: boolean;
  last_opened_at: number | null;
}

export interface LocalWorkspace {
  workspace_id: string;
  name: string;
  roots: LocalRoot[];
}

export interface ActivityRow {
  id: number;
  at: string;
  actor: string;
  issue_key: string | null;
  run_id: string | null;
  stage: string | null;
  action: string;
  payload: string | null;
}

export async function listLocalWorkspaces(): Promise<LocalWorkspace[]> {
  return (await call<{ workspaces: LocalWorkspace[] }>("GET", "/v1/views/workspaces")).workspaces;
}

export async function pruneWorkspace(workspaceId: string): Promise<string[]> {
  return (await call<{ removed: string[] }>("POST", `/v1/workspaces/${encodeURIComponent(workspaceId)}/prune`)).removed;
}

export async function getInbox(): Promise<InboxItem[]> {
  return (await call<{ items: InboxItem[] }>("GET", "/v1/views/inbox")).items;
}

export async function getActivity(limit = 40): Promise<ActivityRow[]> {
  return (await call<{ activity: ActivityRow[] }>("GET", `/v1/activity?limit=${limit}`)).activity;
}

export interface StageCompleteResult {
  current_stage: string;
  downstream_ready: boolean;
}

export interface TelemetryStageReport {
  name: string;
  skill: string | null;
  completed: boolean;
  duration_ms?: number | null;
}

export interface TelemetryAgentGap {
  doc_id: string;
  skill?: string | null;
  missing: string[];
}

export interface TelemetryRunReport {
  run_id: string;
  issue_key?: string | null;
  pipeline?: string | null;
  span_count: number;
  stages: TelemetryStageReport[];
  doc_checks: {
    total: number;
    passed: number;
    failed: number;
    by_skill: Record<string, { passed: number; failed: number }>;
  };
  agent_coverage: {
    gen_ai_chat: boolean;
    run_score: boolean;
    decision: boolean;
    gaps: TelemetryAgentGap[];
  };
  status: string;
}

export interface TelemetrySpan {
  ts: string;
  span: string;
  [key: string]: string;
}

export interface TelemetryRunDetail {
  report: TelemetryRunReport;
  spans: TelemetrySpan[];
}

export interface TaskNode {
  task_id: string;
  title: string;
  journey_stage: string;
  product: string;
  related_next_tasks: string[];
  related_intents: string[];
  file_path: string;
}

export interface TaskGraph {
  nodes: TaskNode[];
}

export function useRefresh(callback: () => void) {
  useEffect(() => onChange(callback), [callback]);
}

export async function getInitialDir(): Promise<string> {
  return invoke("get_initial_dir");
}

export async function getActiveProject(): Promise<ProjectInfo | null> {
  return invoke("get_active_project");
}

export async function resolveStartupProject(
  cliProject?: string
): Promise<string | null> {
  return invoke("resolve_startup_project", { cliProject: cliProject ?? null });
}

export async function workspaceNeedsBootstrap(path: string): Promise<boolean> {
  return invoke("workspace_needs_bootstrap_cmd", { path });
}

export async function openProject(
  path: string,
  confirmBootstrap = false
): Promise<ProjectInfo> {
  return invoke("open_project_cmd", { path, confirmBootstrap });
}

export async function listRegisteredProjects(): Promise<ProjectsList> {
  return invoke("list_registered_projects");
}

export async function removeRegisteredProject(name: string): Promise<void> {
  return invoke("remove_registered_project", { name });
}

export async function pickProjectDirectory(): Promise<string | null> {
  return invoke("pick_project_directory");
}

export function useProjectSession() {
  const [project, setProject] = useState<ProjectInfo | null>(null);
  const [bootstrapPromptPath, setBootstrapPromptPath] = useState<string | null>(
    null
  );
  const bootstrapResolverRef = useRef<
    ((info: ProjectInfo | null) => void) | null
  >(null);

  const syncProject = useCallback(async (info: ProjectInfo) => {
    setCurrentProject(info.path);
    reconnectChanges();
    setProject(info);
  }, []);

  const finishBootstrapPrompt = useCallback((confirmed: boolean) => {
    const path = bootstrapPromptPath;
    setBootstrapPromptPath(null);
    const resolve = bootstrapResolverRef.current;
    bootstrapResolverRef.current = null;
    if (!path || !resolve) return;
    if (!confirmed) {
      resolve(null);
      return;
    }
    openProject(path, true)
      .then((info) => {
        setProject(info);
        resolve(info);
      })
      .catch(() => resolve(null));
  }, [bootstrapPromptPath]);

  const openProjectDir = useCallback(async (path: string) => {
    const trimmed = path.trim();
    if (!trimmed) return null;
    const needs = await workspaceNeedsBootstrap(trimmed);
    if (needs) {
      return new Promise<ProjectInfo | null>((resolve) => {
        bootstrapResolverRef.current = resolve;
        setBootstrapPromptPath(trimmed);
      });
    }
    const info = await openProject(trimmed, false);
    setProject(info);
    return info;
  }, []);

  const closeProject = useCallback(() => {
    setCurrentProject(null);
    setProject(null);
  }, []);

  return {
    project,
    dir: project?.path ?? null,
    projectName: project?.name ?? null,
    syncProject,
    openProjectDir,
    closeProject,
    bootstrapPromptPath,
    finishBootstrapPrompt,
  };
}

export async function getWorkspaceInfo(): Promise<WorkspaceInfo> {
  return invoke("get_workspace_info");
}

export async function listIssues(): Promise<IssueInfo[]> {
  return invoke("list_issues");
}

export async function createIssue(params: {
  issueType: string;
  title: string;
  productId: string;
  pipeline?: string;
  priority?: string;
  description?: string;
  linkedTaskIds?: string[];
  proposedTasks?: [string, string | null][];
  topic?: string;
  after?: string[];
}): Promise<IssueInfo> {
  return invoke("create_issue", {
    issueType: params.issueType,
    title: params.title,
    productId: params.productId,
    pipeline: params.pipeline,
    priority: params.priority,
    description: params.description,
    linkedTaskIds: params.linkedTaskIds ?? null,
    proposedTasks: params.proposedTasks ?? null,
    topic: params.topic,
    after: params.after,
  });
}

export async function getProductHealth(
  product: string
): Promise<ProductHealthReport> {
  return invoke("get_product_health", { product });
}

export async function startIssue(key: string): Promise<string> {
  return invoke("start_issue", { key });
}

export async function listDocsForRun(runId: string): Promise<DocInfo[]> {
  return invoke("list_docs_for_run", { runId });
}

export async function readDoc(docId: string): Promise<DocFull> {
  return invoke("read_doc", { docId });
}

export async function getPipelineStatus(
  runId: string
): Promise<PipelineStatusFull> {
  return invoke("get_pipeline_status", { runId });
}

export async function completeStage(
  runId: string,
  stageName: string,
  confirm: boolean
): Promise<StageCompleteResult> {
  return invoke("complete_stage", { runId, stageName, confirm });
}

export async function scanTaskGraph(): Promise<TaskGraph> {
  return invoke("scan_task_graph");
}

export async function listProductNames(): Promise<string[]> {
  return invoke("list_product_names");
}

export interface TaskFull {
  task_id: string;
  title: string;
  journey_stage: string;
  product: string;
  file_path: string;
  frontmatter: Record<string, unknown>;
  body: string;
}

export interface IntentFileFull {
  product: string;
  file: string;
  content: string;
}

export interface IntentRef {
  reference: string;
  file: string;
  block: string;
  product: string;
}

export interface ProposedTaskHint {
  title: string;
  journey_stage: string | null;
  source: string;
}

export interface IssueGuidance {
  product: string | null;
  pipeline_stage: string | null;
  hint: string;
  linked_tasks: TaskNode[];
  proposed_tasks: ProposedTaskHint[];
  recommended_tasks: TaskNode[];
  related_intents: IntentRef[];
}

export async function scanProductTaskGraph(
  product: string
): Promise<TaskGraph> {
  return invoke("scan_product_task_graph", { product });
}

export async function getIssueGuidance(
  issueKey: string
): Promise<IssueGuidance> {
  return invoke("get_issue_guidance", { issueKey });
}

export async function getCreateIssueFormOptions(): Promise<CreateIssueFormOptions> {
  return invoke("get_create_issue_form_options");
}

export async function getProjectConfig(): Promise<ProjectConfigDto> {
  return invoke("get_project_config");
}

export async function saveProjectConfig(
  input: SaveProjectConfigInput
): Promise<ProjectConfigDto> {
  return invoke("save_project_config_cmd", { input });
}

export interface ProjectContextDto {
  path: string;
  content: string;
  exists: boolean;
}

export async function getProjectContextMd(): Promise<ProjectContextDto> {
  return invoke("get_project_context_md");
}


export interface StageCatalogEntry {
  name: string;
  skills: string[];
  description: string;
  depends_on: string[];
  requires_approval: boolean;
}

export interface PipelineCatalogEntry {
  name: string;
  description: string;
  scale: string;
  keywords: string[];
  category: string;
  stage_count: number;
  approval_count: number;
  stages: StageCatalogEntry[];
  recommended: boolean;
}

export interface SkillArtifactEntry {
  artifact_type: string;
  description: string;
}

export interface SkillStateEntry {
  name: string;
  requires_approval: boolean;
  is_initial: boolean;
  is_final: boolean;
}

export interface SkillCatalogEntry {
  name: string;
  version: string;
  description: string;
  artifacts: SkillArtifactEntry[];
  workflow_states: SkillStateEntry[];
  used_in_pipelines: string[];
  standalone: boolean;
  guide_path: string;
}

export interface WorkflowCatalog {
  workflow_profile: string;
  workflow_profile_label: string;
  default_pipeline_by_type: Record<string, string>;
  pipelines: PipelineCatalogEntry[];
  skills: SkillCatalogEntry[];
}


export type IssueGroupBy = "none" | "product" | "pipeline" | "epic";
