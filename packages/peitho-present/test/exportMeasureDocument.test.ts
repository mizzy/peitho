import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { JSDOM, VirtualConsole } from "jsdom";
import { expect, it } from "vitest";

// Rust's drift assertion owns this complete document, including both bundles
// and the actual expansion call. Do not reconstruct its bootstrap here.
const rustDocument = readFileSync(resolve("test/fixtures/export-measure-document.html"), "utf8");
type CaptureApi = ((options: { timeoutMs: number; quietPeriodMs: number }) => Promise<string>) & {
  isolateRaster(identity: { key: string; step: number; fragment: string }): string;
  restoreRaster(): null;
  prepareBackground(identity: { key: string; step: number }): string;
};

async function documentWith(scenario = "", setup?: (win: JSDOM["window"]) => void): Promise<JSDOM> {
  const dom = new JSDOM(rustDocument, {
    runScripts: "dangerously", virtualConsole: new VirtualConsole(),
    beforeParse(win) {
      win.task7Scenario = scenario;
      win.PeithoViewer = "layout viewer";
      win.PeithoExportMeasure = "layout measure";
      Object.defineProperty(win.document, "fonts", { configurable: true, value: { ready: new Promise(() => {}) } });
      setup?.(win);
    }
  });
  await new Promise<void>((resolve) => dom.window.addEventListener("load", () => resolve(), { once: true }));
  return dom;
}

it("installs the empty static capture layer before layout scripts and step expansion", async () => {
  let atLayoutScript: HTMLStyleElement | null | undefined;
  const dom = await documentWith("", win => {
    let runs = 0;
    Object.defineProperty(win, "layoutRuns", { configurable: true,
      get: () => runs,
      set(value: number) {
        runs = value;
        atLayoutScript = win.document.querySelector<HTMLStyleElement>("style[data-peitho-export-capture]");
      }
    });
  });
  try {
    const doc = dom.window.document;
    const node = doc.querySelector<HTMLStyleElement>("style[data-peitho-export-capture]")!;
    expect(atLayoutScript).toBe(node);
    expect(Array.from(doc.querySelectorAll("[data-peitho-export-capture]"))).toEqual([node]);
    expect(Array.from(node.attributes, attribute => [attribute.name, attribute.value]))
      .toEqual([["data-peitho-export-capture", ""]]);
    expect(node.sheet).toBe(doc.styleSheets[0]);
    expect(node.sheet!.cssRules).toHaveLength(1);
    const layer = node.sheet!.cssRules[0] as CSSLayerBlockRule;
    expect(layer.name).toBe("peitho-export-capture");
    expect(layer.cssRules).toHaveLength(0);
    expect(doc.querySelectorAll("[data-peitho-step]")).toHaveLength(3);
  } finally { dom.window.close(); }
});

it("executes Rust's document: announces once, expands without rerunning scripts, and scopes both bundles", async () => {
  const dom = await documentWith();
  try {
    const win = dom.window;
    const root = win.document.documentElement;
    expect(root.getAttribute("data-peitho-export-ready")).toBe("true");
    expect(root.hasAttribute("data-peitho-export-error")).toBe(false);
    expect(win.hadBacklog).toBe(true);
    expect(win.layoutRuns).toBe(1);
    expect(win.announcements).toBe(1);
    expect(root.hasAttribute("data-peitho-export-measure-error")).toBe(false);
    expect(win.PeithoViewer).toBe("layout viewer");
    expect(win.PeithoExportMeasure).toBe("layout measure");
    const pages = Array.from(win.document.querySelectorAll<HTMLElement>("section.peitho-slide"));
    expect(pages.map((page) => page.dataset.peithoStep)).toEqual(["0", "1", "2"]);
    expect(pages.every((page) => page.dataset.announced === "true" && page.dataset.peithoPageNumber === "1")).toBe(true);
    expect(pages.map((page) => page.querySelectorAll("[data-reveal-hidden]").length)).toEqual([2, 1, 0]);
    expect(pages.every((page) => page.querySelector("h2:empty + .slot-body") !== null)).toBe(true);
    expect(win.document.querySelector("slot")).toBeNull();
    const measure = Reflect.get(win.document, Symbol.for("peitho.export.measure")) as CaptureApi;
    const capture = measure as CaptureApi;
    expect(() => capture.prepareBackground({ key: "slide", step: 0 })).toThrow(/ExportCaptureStateError.*measurement/i);
    expect(() => capture.isolateRaster({ key: "slide", step: 0, fragment: "body:0" }))
      .toThrow(/ExportCaptureStateError.*measurement/i);
    expect(() => capture.restoreRaster()).toThrow(/ExportCaptureStateError.*measurement/i);
    // Invoke the real embedded measurer; its font timeout also proves option forwarding.
    await expect(measure({ timeoutMs: 1, quietPeriodMs: 500 })).rejects.toThrow(/font/i);
    expect(root.hasAttribute("data-peitho-export-measure-error")).toBe(true);
  } finally {
    dom.window.close();
  }
});

it("Rust's ready signal precedes load completion while its measurement entry point waits before fonts", async () => {
  const fontStates: DocumentReadyState[] = [];
  let atReady: { state: DocumentReadyState; ready: string | null; fontReads: number } | undefined;
  let result: Promise<unknown> | undefined;
  const dom = await documentWith("", (win) => {
    Object.defineProperty(win.document, "fonts", { configurable: true, value: {
      get ready() {
        fontStates.push(win.document.readyState);
        return new Promise(() => {});
      }
    } });
    win.addEventListener("DOMContentLoaded", () => {
      const measure = Reflect.get(win.document, Symbol.for("peitho.export.measure")) as
        CaptureApi;
      result = measure({ timeoutMs: 20, quietPeriodMs: 500 }).catch((error: unknown) => error);
      atReady = { state: win.document.readyState,
        ready: win.document.documentElement.getAttribute("data-peitho-export-ready"), fontReads: fontStates.length };
    }, { once: true });
  });
  try {
    expect(await result).toMatchObject({ message: "document.fonts.ready timed out after 20ms" });
    expect(atReady).toEqual({ state: "interactive", ready: "true", fontReads: 0 });
    expect(fontStates).toEqual(["complete"]);
    expect(dom.window.document.documentElement.getAttribute("data-peitho-export-ready")).toBe("true");
  } finally {
    dom.window.close();
  }
});

it.each([undefined, {}])("Rust's measurement entry point explicitly rejects missing quietPeriodMs: %s", async (options) => {
  const dom = await documentWith();
  try {
    const measure = Reflect.get(dom.window.document, Symbol.for("peitho.export.measure"));
    await expect(options === undefined ? measure() : measure(options)).rejects.toThrow(
      "Invalid export measurement quietPeriodMs: expected a finite number greater than 0");
  } finally {
    dom.window.close();
  }
});

it("keeps the first layout error terminal and never publishes ready", async () => {
  const dom = await documentWith("layout-error");
  try {
    const root = dom.window.document.documentElement;
    expect(root.getAttribute("data-peitho-export-error")).toBe("first layout failure");
    expect(root.hasAttribute("data-peitho-export-ready")).toBe(false);
    expect(dom.window.announcements).toBeUndefined();
  } finally {
    dom.window.close();
  }
});

it("propagates the shared expander's canvas error without publishing ready", async () => {
  const dom = await documentWith("canvas-error");
  try {
    const root = dom.window.document.documentElement;
    expect(dom.window.announcements).toBe(1);
    expect(root.getAttribute("data-peitho-export-error")).toMatch(/Unable to copy canvas 1 for slide "slide"/);
    expect(root.hasAttribute("data-peitho-export-ready")).toBe(false);
  } finally {
    dom.window.close();
  }
});

it("a nonbubbling resource error on a broken img is terminal through the capture listener", async () => {
  const dom = await documentWith("resource-error");
  try {
    const root = dom.window.document.documentElement;
    expect(root.getAttribute("data-peitho-export-error")).toMatch(/Unable to load.*broken\.png/);
    expect(root.hasAttribute("data-peitho-export-ready")).toBe(false);
    expect(dom.window.announcements).toBeUndefined();
  } finally {
    dom.window.close();
  }
});

it("handles late unhandled rejections as terminal even after readiness", async () => {
  const dom = await documentWith();
  try {
    const win = dom.window;
    const measure = Reflect.get(win.document, Symbol.for("peitho.export.measure")) as CaptureApi;
    const rejection = new win.Event("unhandledrejection");
    Object.defineProperty(rejection, "reason", { value: new win.Error("async layout failed") });
    win.dispatchEvent(rejection);
    win.dispatchEvent(new win.ErrorEvent("error", { message: "secondary failure" }));
    expect(win.document.documentElement.getAttribute("data-peitho-export-error")).toBe("async layout failed");
    expect(win.document.documentElement.hasAttribute("data-peitho-export-ready")).toBe(false);
    await expect(measure({ timeoutMs: 20, quietPeriodMs: 500 })).rejects.toThrow("async layout failed");
    const capture = measure as CaptureApi;
    expect(() => capture.prepareBackground({ key: "slide", step: 0 })).toThrow("async layout failed");
    expect(() => capture.isolateRaster({ key: "slide", step: 0, fragment: "body:0" })).toThrow("async layout failed");
    expect(() => capture.restoreRaster()).toThrow("async layout failed");
  } finally {
    dom.window.close();
  }
});
