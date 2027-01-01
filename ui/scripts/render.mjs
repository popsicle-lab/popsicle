// The real pages of the web UI in Node: modules by Vite, answers of the API given by the caller.
import { strict as assert } from "node:assert";
import { fileURLToPath } from "node:url";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createServer } from "vite";

const store = () => {
  const kept = new Map();
  return { getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => kept.set(k, v), removeItem: (k) => kept.delete(k) };
};
const answers = new Map();
globalThis.sessionStorage = store();
globalThis.localStorage = store();
globalThis.window = {
  location: { hash: "", pathname: "/", search: "", host: "test", protocol: "http:" },
  matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {} }),
  addEventListener() {},
  removeEventListener() {},
};
globalThis.document = { documentElement: { classList: { contains: () => false, toggle() {} }, dataset: {}, style: {} } };
globalThis.fetch = async (path) => {
  assert(answers.has(path), `${path} was not expected`);
  return { ok: true, status: 200, json: async () => answers.get(path) };
};

/** `work({ load, show })`: `load` a module of `src/`; `show` a page as it is once `data` is there. */
export async function withPages(work) {
  const server = await createServer({
    root: fileURLToPath(new URL("..", import.meta.url)),
    server: { middlewareMode: true, ws: false },
    appType: "custom",
    logLevel: "error",
    optimizeDeps: { noDiscovery: true },
  });
  try {
    const load = (path) => server.ssrLoadModule(path);
    const { call } = await load("/src/lib/api.ts");
    const { LocaleProvider } = await load("/src/i18n/LocaleContext.tsx");
    const show = async (page, props, data, locale = "en") => {
      for (const [path, answer] of Object.entries(data)) {
        answers.set(path, answer);
        await call("GET", path);
      }
      return renderToStaticMarkup(createElement(LocaleProvider, { locale }, createElement(page, { navigate() {}, ...props })));
    };
    await work({ load, show });
  } finally {
    await server.close();
  }
}
