import { useCallback, useEffect, useState } from "react";
import {
  getProjectConfig,
  saveProjectConfig,
  type ProjectConfigDto,
} from "../hooks/useApi";
import { normalizeLocale, useLocale } from "../i18n/LocaleContext";
import { problem } from "../lib/api";
import { StorageView } from "./StorageView";
import { Loading } from "../components/Loading";
import { NativeSelect } from "@/components/ui/native-select";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";

interface Props {
  onSaved?: () => void;
}

export function SettingsView({ onSaved }: Props) {
  const { m, setLocale } = useLocale();
  const [config, setConfig] = useState<ProjectConfigDto | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const cfg = await getProjectConfig();
      setConfig(cfg);
      setLocale(normalizeLocale(cfg.language));
    } catch (e) {
      setError(problem(e));
    } finally {
      setLoading(false);
    }
  }, [setLocale]);

  useEffect(() => {
    load();
  }, [load]);

  const update = <K extends keyof ProjectConfigDto>(
    key: K,
    value: ProjectConfigDto[K]
  ) => {
    setConfig((c) => (c ? { ...c, [key]: value } : c));
    setSaved(false);
    if (key === "language" && typeof value === "string") {
      setLocale(normalizeLocale(value));
    }
  };

  const handleSave = async () => {
    if (!config) return;
    setSaving(true);
    setError(null);
    try {
      const next = await saveProjectConfig({
        language: config.language,
        products_dir: config.products_dir,
        default_product: config.default_product,
        workflow_profile: config.workflow_profile,
        sync_agents_md: config.sync_agents_md,
        inject_on_run: config.inject_on_run,
        approval_mode: config.approval_mode,
      });
      setConfig(next);
      setLocale(normalizeLocale(next.language));
      setSaved(true);
      onSaved?.();
    } catch (e) {
      setError(problem(e));
    } finally {
      setSaving(false);
    }
  };

  if (loading) {
    return (
      <div className="page">
        <div className="card">
          <Loading rows={6} />
        </div>
      </div>
    );
  }

  if (!config) {
    return (
      <div className="card border-destructive/40 bg-destructive/10 p-6 text-sm text-destructive">
        {error ?? m.settings.loadError}
      </div>
    );
  }

  return (
    <div className="page mx-auto flex max-w-2xl flex-col gap-6">
      <div>
        <h1 className="page-title">{m.settings.title}</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          {m.settings.intro}
        </p>
      </div>

      <section className="card space-y-5 p-5">
        <div>
          <label className="mb-1.5 block text-sm font-medium">
            {m.settings.language}
          </label>
          <NativeSelect
            className="w-full max-w-xs"
            value={config.language}
            onChange={(e) => update("language", e.target.value)}
          >
            <option value="zh-CN">简体中文</option>
            <option value="en">English</option>
          </NativeSelect>
          <p className="mt-1 text-xs text-muted-foreground">
            {m.settings.languageHint}
          </p>
        </div>

        <div>
          <label className="mb-1.5 block text-sm font-medium">
            {m.settings.productsDir}
          </label>
          <Input
            type="text"
            className="max-w-md"
            value={config.products_dir}
            onChange={(e) => update("products_dir", e.target.value)}
            placeholder="products"
          />
          <p className="mt-1 text-xs text-muted-foreground">
            {m.settings.productsDirHint}
          </p>
        </div>

        <div>
          <label className="mb-1.5 block text-sm font-medium">
            {m.settings.defaultProduct}
          </label>
          <NativeSelect
            className="w-full max-w-md"
            value={config.default_product}
            onChange={(e) => update("default_product", e.target.value)}
          >
            <option value="">{m.settings.defaultProductNone}</option>
            {config.product_options.map((p) => (
              <option key={p} value={p}>
                {p}
              </option>
            ))}
          </NativeSelect>
          <p className="mt-1 text-xs text-muted-foreground">
            {m.settings.defaultProductHint}
          </p>
        </div>

        <div>
          <label className="mb-1.5 block text-sm font-medium">
            {m.settings.workflowProfile}
          </label>
          <NativeSelect
            className="w-full max-w-md"
            value={config.workflow_profile}
            onChange={(e) => update("workflow_profile", e.target.value)}
          >
            <option value="daily-dev">{m.settings.profileDailyDev}</option>
            <option value="migration">{m.settings.profileMigration}</option>
            <option value="pm-spec-only">{m.settings.profilePmSpec}</option>
            <option value="opc-full">{m.settings.profileOpcFull}</option>
          </NativeSelect>
          <p className="mt-1 text-xs text-muted-foreground">
            {m.settings.workflowProfileHint}
          </p>
        </div>

        <div>
          <label className="mb-1.5 block text-sm font-medium">
            {m.settings.approvalMode}
          </label>
          <NativeSelect
            className="w-full max-w-md"
            value={config.approval_mode}
            onChange={(e) =>
              update(
                "approval_mode",
                e.target.value as ProjectConfigDto["approval_mode"]
              )
            }
          >
            <option value="manual">{m.settings.approvalManual}</option>
            <option value="auto">{m.settings.approvalAuto}</option>
            <option value="delegate-dangerous">
              {m.settings.approvalDelegate}
            </option>
          </NativeSelect>
          <p className="mt-1 text-xs text-muted-foreground">
            {m.settings.approvalHint}
          </p>
        </div>

        <div className="space-y-3 border-t pt-4">
          <label className="flex cursor-pointer items-center gap-2.5 text-sm">
            <input
              type="checkbox"
              className="h-4 w-4 rounded border-input"
              checked={config.sync_agents_md}
              onChange={(e) => update("sync_agents_md", e.target.checked)}
            />
            {m.settings.syncAgents}
          </label>
          <label className="flex cursor-pointer items-center gap-2.5 text-sm">
            <input
              type="checkbox"
              className="h-4 w-4 rounded border-input"
              checked={config.inject_on_run}
              onChange={(e) => update("inject_on_run", e.target.checked)}
            />
            {m.settings.injectOnRun}
          </label>
        </div>
      </section>

      <div className="flex items-center gap-3">
        <Button
          type="button"
          size="sm"
          disabled={saving}
          onClick={handleSave}
        >
          {saving ? m.settings.saving : m.settings.save}
        </Button>
        {saved && (
          <span className="text-sm text-success">
            {m.settings.saved}
          </span>
        )}
        {error && (
          <span className="text-sm text-destructive">{error}</span>
        )}
      </div>

      <p className="text-xs text-muted-foreground">
        {m.settings.configPath}：{config.config_path}
      </p>

      <StorageView />
    </div>
  );
}
