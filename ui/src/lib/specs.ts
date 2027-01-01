import { useEffect, useState } from "react";
import type { Page } from "../app/router";
import { useLoad } from "../hooks/useLoad";

/** `GET /v1/specs/search`. */
export interface Hit {
  kind: "rule" | "promise" | "task" | "decision";
  product: string;
  id: string;
  name: string;
  about: string;
}

export interface Found {
  hits: Hit[];
  more: number;
  unread: [string, string][];
}

/** `GET /v1/products/{id}/records`. */
export interface DecisionRecord {
  id: string;
  title: string;
  status: string;
  date: string;
  /** Empty: about every product. */
  product: string;
  file: string;
}

export function useSpecSearch(query: string, limit: number) {
  const [asked, setAsked] = useState("");
  // Not while one is still typing.
  useEffect(() => {
    const timer = window.setTimeout(() => setAsked(query.trim()), 200);
    return () => window.clearTimeout(timer);
  }, [query]);
  const found = useLoad<Found>(asked ? `/v1/specs/search?q=${encodeURIComponent(asked)}&limit=${limit}` : null);
  return { ...found, data: asked ? found.data : null, asked };
}

export function pageOf(hit: Hit): Page {
  switch (hit.kind) {
    case "rule":
      return { kind: "products", product: hit.product, tab: "map", rule: hit.id };
    case "promise":
      return { kind: "products", product: hit.product, tab: "map", promise: hit.name };
    case "task":
      return { kind: "task", product: hit.product, taskId: hit.id };
    case "decision":
      return { kind: "record", product: hit.product, id: hit.id };
  }
}

/** The records a source names: `PDR-031`, `ADR-035/PDR-008`, `PDR-024, Decision 3`. */
export const recordsIn = (source: string) => [...new Set(source.match(/\b[A-Z]*DR-\d+\b/g) ?? [])];
