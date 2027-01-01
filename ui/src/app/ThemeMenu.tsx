import { Monitor, Moon, Sun } from "lucide-react";
import { useT } from "../i18n/t";
import { setTheme, useTheme, type Theme } from "../lib/theme";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuRadioGroup, DropdownMenuRadioItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";

const ICON = { system: Monitor, light: Sun, dark: Moon };

export function ThemeMenu() {
  const t = useT();
  const theme = useTheme();
  const words: Record<Theme, string> = { system: t("跟随系统", "System"), light: t("浅色", "Light"), dark: t("深色", "Dark") };
  const Icon = ICON[theme];
  return (
    <DropdownMenu>
      <DropdownMenuTrigger render={<Button variant="ghost" size="icon-sm" title={words[theme]} aria-label={t(`外观：${words[theme]}`, `Theme: ${words[theme]}`)} />}>
        <Icon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" side="top">
        <DropdownMenuRadioGroup value={theme} onValueChange={(v) => setTheme(v as Theme)}>
          {(Object.keys(words) as Theme[]).map((k) => (
            <DropdownMenuRadioItem key={k} value={k}>
              {words[k]}
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
