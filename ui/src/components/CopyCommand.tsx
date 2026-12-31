import { useState } from "react";
import { Check, Copy } from "lucide-react";
import { useT } from "../i18n/t";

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
    <button type="button" className="icon-btn shrink-0" onClick={copy} title={done ? t("已复制", "Copied") : t(`复制命令：${command}`, `Copy the command: ${command}`)} aria-label={t("复制命令", "Copy the command")}>
      {done ? <Check className="h-3.5 w-3.5 text-[var(--accent-green)]" /> : <Copy className="h-3.5 w-3.5" />}
    </button>
  );
  if (short) return button;
  return (
    <span className="command">
      <code>{command}</code>
      {button}
    </span>
  );
}
