import type { Messages } from "../i18n/messages";

export function issueTypeLabel(type: string, m: Messages): string {
  const map: Record<string, string> = {
    product: m.issues.typeProduct,
    technical: m.issues.typeTechnical,
    bug: m.issues.typeBug,
    idea: m.issues.typeIdea,
  };
  return map[type] ?? type;
}

export function issueStatusLabel(status: string, m: Messages): string {
  const map: Record<string, string> = {
    backlog: m.issues.statusBacklog,
    open: m.issues.statusOpen,
    ready: m.issues.statusReady,
    in_progress: m.issues.statusInProgress,
    done: m.issues.statusDone,
    completed: m.issues.statusDone,
    active: m.issues.statusInProgress,
  };
  return map[status] ?? status.replace(/_/g, " ");
}

export function workflowProfileLabel(profile: string, m: Messages): string {
  const map: Record<string, string> = {
    "daily-dev": m.settings.profileDailyDev,
    migration: m.settings.profileMigration,
    "pm-spec-only": m.settings.profilePmSpec,
    "opc-full": m.settings.profileOpcFull,
  };
  return map[profile] ?? profile;
}
