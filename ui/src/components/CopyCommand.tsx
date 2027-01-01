import { useState } from "react";
import { Check, Copy } from "lucide-react";
import { useT } from "../i18n/t";
import { Button } from "@/components/ui/button";

/** A command to run in a terminal; `short`: only the button. */
export function CopyCommand({ command, short = false }: { command: string; short?: boolean }) {
  const t = useT();
  const [done, setDone] = useState(false);
  const copy = () => {
    void navigator.clipboard.writeText(command).then(() => {
      setDone(true);
      window.setTimeout(() => setDone(false), 1500);
    });
  };
  const button = (
    <Button type="button" variant="ghost" size="icon-sm" className="shrink-0" onClick={copy} title={done ? t("已复制", "Copied") : t(`复制命令：${command}`, `Copy the command: ${command}`)} aria-label={t("复制命令", "Copy the command")}>
      {done ? <Check className="h-3.5 w-3.5 text-success" /> : <Copy className="h-3.5 w-3.5" />}
    </Button>
  );
  if (short) return button;
  return (
    <span className="flex w-full items-center gap-2 rounded-md bg-muted py-1 pr-1.5 pl-2.5">
      <code className="min-w-0 flex-1 text-xs wrap-anywhere">{command}</code>
      {button}
    </span>
  );
}
