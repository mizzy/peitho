import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { JSDOM, VirtualConsole } from "jsdom";
import { expect, it } from "vitest";

const template = readFileSync(resolve("../../crates/peitho-core/src/pptx_measure_bootstrap.js"), "utf8");
const viewer = readFileSync(resolve("dist/viewer.js"), "utf8");

async function documentWith(layoutScript = "", expansion?: string): Promise<JSDOM> {
  const bootstrap = template
    .replace("__PEITHO_VIEWER_JS__", viewer)
    .replace("__PEITHO_PPTX_SLIDES__", '[{"key":"slide","index":0,"revealSteps":2}]')
    .replace("__PEITHO_PPTX_EXPAND__", expansion ?? `
      document.head.appendChild(PeithoViewer.createStepStateStyle(document));
      PeithoViewer.expandRevealStepPages(document, slides);`)
    .replace("__PEITHO_MEASURE_JS__", `var PeithoPptxMeasure = {
      measurePptx(doc, options) {
        window.measuredOptions = options;
        return Promise.resolve(JSON.stringify({ pages: doc.querySelectorAll("section.peitho-slide").length }));
      }
    };`);
  const dom = new JSDOM(`<!doctype html><html><head>
    <script>window.PeithoViewer = "layout viewer"; window.PeithoPptxMeasure = "layout measure";</script>
    <script>${bootstrap}</script></head><body><div class="peitho-slide-wrap">
    <section class="peitho-slide" data-slide-key="slide" data-peitho-step="2" data-peitho-page-number="1">
      <p data-reveal-step="1">First.</p><p data-reveal-step="2">Second.</p>
      <script>
        window.layoutRuns = (window.layoutRuns ?? 0) + 1;
        window.hadBacklog = Array.isArray(window.__peithoShadowRoots);
        window.addEventListener("peitho:shadow-mounted", (event) => {
          window.announcements = (window.announcements ?? 0) + 1;
          event.detail.root.setAttribute("data-announced", "true");
        });
        ${layoutScript}
      </script>
    </section></div></body></html>`, { runScripts: "dangerously", virtualConsole: new VirtualConsole() });
  await new Promise<void>((resolve) => dom.window.addEventListener("load", () => resolve(), { once: true }));
  return dom;
}

it("announces once before expansion, clones without rerunning scripts, and exposes a scoped JSON entry point", async () => {
  const dom = await documentWith();
  try {
    const win = dom.window;
    const root = win.document.documentElement;
    expect(root.getAttribute("data-peitho-pptx-ready")).toBe("true");
    expect(root.hasAttribute("data-peitho-pptx-error")).toBe(false);
    expect(win.hadBacklog).toBe(true);
    expect(win.layoutRuns).toBe(1);
    expect(win.announcements).toBe(1);
    expect(win.measuredOptions).toBeUndefined();
    expect(win.PeithoViewer).toBe("layout viewer");
    expect(win.PeithoPptxMeasure).toBe("layout measure");
    const pages = Array.from(win.document.querySelectorAll<HTMLElement>("section.peitho-slide"));
    expect(pages.map((page) => page.dataset.peithoStep)).toEqual(["0", "1", "2"]);
    expect(pages.every((page) => page.dataset.announced === "true" && page.dataset.peithoPageNumber === "1")).toBe(true);
    expect(pages.map((page) => page.querySelectorAll("[data-reveal-hidden]").length)).toEqual([2, 1, 0]);
    const measure = Reflect.get(win.document, Symbol.for("peitho.pptx.measure")) as (options: { timeoutMs: number }) => Promise<string>;
    expect(await measure({ timeoutMs: 42 })).toBe('{"pages":3}');
    expect(win.measuredOptions).toEqual({ timeoutMs: 42 });
  } finally {
    dom.window.close();
  }
});

it("keeps the first layout error terminal and never publishes ready", async () => {
  const dom = await documentWith(`
    window.dispatchEvent(new ErrorEvent("error", { message: "first layout failure" }));
    window.dispatchEvent(new ErrorEvent("error", { message: "later layout failure" }));`);
  try {
    const root = dom.window.document.documentElement;
    expect(root.getAttribute("data-peitho-pptx-error")).toBe("first layout failure");
    expect(root.hasAttribute("data-peitho-pptx-ready")).toBe(false);
    expect(dom.window.announcements).toBeUndefined();
  } finally {
    dom.window.close();
  }
});

it("propagates expansion errors without publishing ready", async () => {
  const dom = await documentWith("", 'throw new Error("expansion failed for slide");');
  try {
    const root = dom.window.document.documentElement;
    expect(dom.window.announcements).toBe(1);
    expect(root.getAttribute("data-peitho-pptx-error")).toBe("expansion failed for slide");
    expect(root.hasAttribute("data-peitho-pptx-ready")).toBe(false);
  } finally {
    dom.window.close();
  }
});

it("handles late unhandled rejections as terminal even after readiness", async () => {
  const dom = await documentWith();
  try {
    const win = dom.window;
    const measure = Reflect.get(win.document, Symbol.for("peitho.pptx.measure")) as () => Promise<string>;
    const rejection = new win.Event("unhandledrejection");
    Object.defineProperty(rejection, "reason", { value: new win.Error("async layout failed") });
    win.dispatchEvent(rejection);
    win.dispatchEvent(new win.ErrorEvent("error", { message: "secondary failure" }));
    expect(win.document.documentElement.getAttribute("data-peitho-pptx-error")).toBe("async layout failed");
    expect(win.document.documentElement.hasAttribute("data-peitho-pptx-ready")).toBe(false);
    await expect(measure()).rejects.toThrow("async layout failed");
  } finally {
    dom.window.close();
  }
});
