import { problem } from "../lib/api";
import { useEffect, useState } from "react";
import { ArrowLeft } from "lucide-react";
import { readIntentFile, type IntentFileFull } from "../hooks/useApi";
import { IntentCodeBlock } from "./IntentCodeBlock";
import { backLabel, type Page } from "../app/router";
import { useT } from "../i18n/t";
import { Loading } from "./Loading";
import { Button } from "@/components/ui/button";

interface Props {
  product: string;
  file: string;
  block?: string;
  returnTo?: Page;
  setPage: (p: Page) => void;
  showBack?: boolean;
}

export function IntentDetailPanel({
  product,
  file,
  block,
  returnTo,
  setPage,
  showBack,
}: Props) {
  const t = useT();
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
      <div className="error-box">
        {error}
      </div>
    );
  }
  if (!intent) {
    return <div className="card"><Loading rows={10} /></div>;
  }

  return (
    <div className="flex flex-col gap-4">
      {showBack && (
        <Button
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
          variant="ghost" size="sm" className="w-fit gap-1.5 px-0"
        >
          <ArrowLeft size={15} /> {backLabel(returnTo, t)}
        </Button>
      )}
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h2 className="text-xl font-bold font-mono">{intent.file}</h2>
          {block && <p className="text-sm text-primary">{block}</p>}
        </div>
      </div>
      <IntentCodeBlock code={intent.content} highlightBlock={block ? `intent ${block}` : undefined} />
    </div>
  );
}
