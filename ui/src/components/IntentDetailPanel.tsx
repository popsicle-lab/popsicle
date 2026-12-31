import { problem } from "../lib/api";
import { useEffect, useState } from "react";
import { ArrowLeft } from "lucide-react";
import { readIntentFile, type IntentFileFull } from "../hooks/useApi";
import { IntentCodeBlock } from "./IntentCodeBlock";
import type { Page } from "../app/router";

interface Props {
  product: string;
  file: string;
  block?: string;
  returnTo?: Page;
  setPage: (p: Page) => void;
  showBack?: boolean;
}

function backLabel(returnTo?: Page): string {
  if (returnTo?.kind === "issue") return `Back to ${returnTo.issueKey}`;
  if (returnTo?.kind === "issues" && returnTo.selectedKey) {
    return `Back to ${returnTo.selectedKey}`;
  }
  return "Back to Products";
}

export function IntentDetailPanel({
  product,
  file,
  block,
  returnTo,
  setPage,
  showBack,
}: Props) {
  const [intent, setIntent] = useState<IntentFileFull | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setError(null);
    readIntentFile(product, file)
      .then(setIntent)
      .catch((e) => setError(problem(e)));
  }, [product, file]);

  if (error) {
    return (
      <div className="text-[var(--accent-red)] p-4 bg-red-500/10 rounded-lg">
        {error}
      </div>
    );
  }
  if (!intent) {
    return <div className="text-[var(--text-secondary)]">Loading…</div>;
  }

  return (
    <div className="flex flex-col gap-4">
      {showBack && (
        <button
          type="button"
          onClick={() =>
            setPage(
              returnTo ?? {
                kind: "products",
                product,
                tab: "map",
                rule: block && `products/${product}/intents/${file}#${block}`,
              }
            )
          }
          className="btn btn-ghost w-fit gap-1.5 px-0"
        >
          <ArrowLeft size={15} /> {backLabel(returnTo)}
        </button>
      )}
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h2 className="text-xl font-bold font-mono">{intent.file}</h2>
          {block && <p className="text-sm text-[var(--accent)]">{block}</p>}
        </div>
      </div>
      <IntentCodeBlock code={intent.content} highlightBlock={block ? `intent ${block}` : undefined} />
    </div>
  );
}
