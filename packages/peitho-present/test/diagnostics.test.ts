import { afterEach, expect, it, vi } from "vitest";
import { readFileSync } from "node:fs";
import { JSDOM } from "jsdom";
import { reportDiagnostic } from "../src/diagnostics";
import { installSyncBridge, serverSyncChannelFactory, type SyncChannel } from "../src/sync";

afterEach(() => {
  delete window.__peithoDiagnostic;
  vi.restoreAllMocks();
});

it("reports through the optional global and never propagates its failures", () => {
  expect(() => reportDiagnostic("absent")).not.toThrow();
  const reporter = vi.fn();
  window.__peithoDiagnostic = reporter;
  reportDiagnostic("example", { ok: true });
  expect(reporter).toHaveBeenCalledWith("example", { ok: true });
  window.__peithoDiagnostic = () => { throw new Error("reporting unavailable"); };
  expect(() => reportDiagnostic("throwing")).not.toThrow();
});

const jsonResponse = (value: unknown): Response => ({
  ok: true, status: 200, json: async () => value
}) as Response;

it.each([
  { cause: "handshake", expectedCauses: ["handshake"] },
  { cause: "message", expectedCauses: ["message", "replay"] },
  { cause: "replay", expectedCauses: ["replay"] }
])("reports swap navigation caused by $cause before each existing navigation", async ({ cause, expectedCauses }) => {
  const reporter = vi.fn();
  window.__peithoDiagnostic = reporter;
  const navigate = vi.fn();
  const fetcher = vi.fn((url: string) => {
    if (url === "/sync") return Promise.resolve(jsonResponse({ seq: 2, index: 1, swapped: cause === "handshake" }));
    if (url === "/sync?seq=2" && cause !== "handshake") {
      return Promise.resolve(jsonResponse({ seq: 3, message: cause === "message" ? { swapped: true } : null, index: 1, swapped: true }));
    }
    return new Promise<Response>(() => {});
  }) as typeof fetch;
  const dispose = installSyncBridge(window, serverSyncChannelFactory({ fetcher }), window, {
    pathname: () => "/present.html", navigate
  });
  await vi.waitFor(() => expect(navigate).toHaveBeenCalledTimes(expectedCauses.length));
  const navigations = reporter.mock.calls
    .map((args, index) => ({ args, order: reporter.mock.invocationCallOrder[index]! }))
    .filter(({ args }) => args[0] === "swap-navigate");
  expect(navigations.map(({ args }) => args)).toEqual(expectedCauses.map((cause) => ["swap-navigate", {
    from: "/present.html", to: "presenter-swapped", cause
  }]));
  for (const [index, report] of navigations.entries()) {
    expect(navigate).toHaveBeenNthCalledWith(index + 1, "presenter-swapped");
    expect(report.order).toBeLessThan(navigate.mock.invocationCallOrder[index]!);
  }
  expect(reporter).toHaveBeenCalledWith("sync-handshake", { seq: 2, index: 1, swapped: cause === "handshake" });
  dispose();
});

it("reports swap requests on known and unknown routes without adding transitions", () => {
  const reporter = vi.fn();
  window.__peithoDiagnostic = reporter;
  vi.spyOn(console, "error").mockImplementation(() => {});
  let path = "/present.html";
  const channel: SyncChannel = { onmessage: null, postMessage: vi.fn(), close() {} };
  const dispose = installSyncBridge(window, () => channel, window, { pathname: () => path });
  window.dispatchEvent(new CustomEvent("peitho:swaprequest"));
  expect(reporter).toHaveBeenCalledWith("swap-request", { routeKnown: true, swapped: true });
  expect(channel.postMessage).toHaveBeenCalledExactlyOnceWith({ swapped: true });
  path = "/unknown";
  window.dispatchEvent(new CustomEvent("peitho:swaprequest"));
  expect(reporter).toHaveBeenCalledWith("swap-request", { routeKnown: false, swapped: null });
  expect(channel.postMessage).toHaveBeenCalledTimes(1);
  dispose();
});

it.each(["ok", "http", "reject", "throw"])("reports swap POST outcome: %s", async (outcome) => {
  const reporter = vi.fn();
  window.__peithoDiagnostic = reporter;
  vi.spyOn(console, "error").mockImplementation(() => {});
  const fetcher = vi.fn((_url: string, init?: RequestInit) => {
    if (init?.method !== "POST") return new Promise<Response>(() => {});
    if (outcome === "throw") throw new Error("offline");
    if (outcome === "reject") return Promise.reject(new Error("offline"));
    if (outcome === "http") return Promise.resolve({ ok: false, status: 503 } as Response);
    return Promise.resolve(jsonResponse({ seq: 4 }));
  }) as typeof fetch;
  const channel = serverSyncChannelFactory({ fetcher })("peitho-sync");
  channel.postMessage({ swapped: true });
  await vi.waitFor(() => expect(reporter).toHaveBeenCalledWith("swap-post", expect.objectContaining({ ok: outcome === "ok" })));
  channel.close();
});

it("reports an existing sync error without interrupting polling", async () => {
  const reporter = vi.fn();
  window.__peithoDiagnostic = reporter;
  vi.spyOn(console, "error").mockImplementation(() => {});
  const channel = serverSyncChannelFactory({
    fetcher: vi.fn(async () => ({ ok: false, status: 503 } as Response)), retryMs: 10000
  })("peitho-sync");
  await vi.waitFor(() => expect(reporter).toHaveBeenCalledWith("sync-error", { message: "Failed to start sync polling: 503" }));
  channel.close();
});

it("the classic reporter records boot, geometry, lifecycle and bounded errors without page content", async () => {
  const source = readFileSync("../../crates/peitho-core/src/present_diagnostics.js", "utf8");
  const dom = new JSDOM("<body>private slide and notes</body>", { url: "http://localhost/presenter-swapped", runScripts: "outside-only" });
  const reports: Record<string, any>[] = [];
  dom.window.fetch = vi.fn(async (_url, options) => {
    expect(options).toMatchObject({ method: "POST" });
    reports.push(JSON.parse(options!.body as string));
    return {} as Response;
  });
  dom.window.eval(source);
  dom.window.document.dispatchEvent(new dom.window.Event("visibilitychange"));
  dom.window.document.dispatchEvent(new dom.window.Event("fullscreenchange"));
  dom.window.dispatchEvent(new dom.window.Event("pagehide"));
  dom.window.dispatchEvent(new dom.window.ErrorEvent("error", { message: "x".repeat(700) }));
  const resource = dom.window.document.createElement("script");
  resource.src = "/shell.js";
  dom.window.document.body.append(resource);
  resource.dispatchEvent(new dom.window.Event("error"));
  const rejection = new dom.window.Event("unhandledrejection");
  Object.defineProperty(rejection, "reason", { value: new Error("rejected") });
  dom.window.dispatchEvent(rejection);
  expect(reports.map((report) => report.event)).toEqual(["boot", "visibilitychange", "fullscreenchange", "pagehide", "error", "error", "error"]);
  for (const report of reports) {
    expect(report).toMatchObject({ page: "/presenter-swapped", pageId: expect.any(String), sinceLoadMs: expect.any(Number), window: {
      screenX: expect.any(Number), screenY: expect.any(Number), outerWidth: expect.any(Number), outerHeight: expect.any(Number),
      innerWidth: expect.any(Number), innerHeight: expect.any(Number), devicePixelRatio: expect.any(Number),
      visibilityState: expect.any(String), hasFocus: expect.any(Boolean), fullscreen: false,
      screen: { width: expect.any(Number), height: expect.any(Number), availLeft: expect.any(Number), availTop: expect.any(Number), availWidth: expect.any(Number), availHeight: expect.any(Number) }
    } });
    expect(report.pageId).toBe(reports[0]!.pageId);
  }
  expect(reports[4]!.message).toHaveLength(500);
  expect(reports[5]!.message).toContain("shell.js");
  expect(reports[6]!.message).toBe("rejected");
  expect(JSON.stringify(reports)).not.toContain("private slide and notes");
  dom.window.fetch = vi.fn(() => { throw new Error("unavailable"); });
  expect(() => dom.window.__peithoDiagnostic!("throwing")).not.toThrow();
  dom.window.fetch = vi.fn(() => Promise.reject(new Error("unavailable")));
  dom.window.__peithoDiagnostic!("rejected");
  await Promise.resolve();
  dom.window.close();
});

it("reserves diagnostic keepalive for pagehide and swap navigation", () => {
  const source = readFileSync("../../crates/peitho-core/src/present_diagnostics.js", "utf8");
  const dom = new JSDOM("<body></body>", { url: "http://localhost/present.html", runScripts: "outside-only" });
  const fetcher = vi.fn(async (_url: unknown, _options?: RequestInit) => ({} as Response));
  dom.window.fetch = fetcher;
  dom.window.eval(source);
  const events = ["config-loaded", "mounted", "boot-failed", "error", "sync-error", "swap-request", "swap-post", "sync-handshake", "visibilitychange", "fullscreenchange", "pagehide", "swap-navigate"];
  for (const event of events) dom.window.__peithoDiagnostic!(event);
  expect(fetcher.mock.calls.map(([, options]) => ({
    event: JSON.parse(options!.body as string).event,
    keepalive: options?.keepalive === true
  }))).toEqual(["boot", ...events].map((event) => ({
    event, keepalive: event === "pagehide" || event === "swap-navigate"
  })));
  dom.window.close();
});

it("centrally caps string messages for every diagnostic event without changing caller fields", () => {
  const source = readFileSync("../../crates/peitho-core/src/present_diagnostics.js", "utf8");
  const dom = new JSDOM("<body></body>", { url: "http://localhost/present.html", runScripts: "outside-only" });
  const fetcher = vi.fn(async (_url: unknown, _options?: RequestInit) => ({} as Response));
  dom.window.fetch = fetcher;
  dom.window.eval(source);
  fetcher.mockClear();
  const fields = Object.freeze({ message: "x".repeat(20 * 1024), ok: false });
  for (const event of ["boot-failed", "sync-error", "swap-post", "error"]) {
    dom.window.__peithoDiagnostic!(event, fields);
  }
  const nonString = { detail: "unchanged" };
  dom.window.__peithoDiagnostic!("error", { message: nonString });
  dom.window.__peithoDiagnostic!("error", { message: 123 });
  const reports = fetcher.mock.calls.map(([, options]) => JSON.parse(options!.body as string));
  for (const report of reports.slice(0, 4)) {
    expect(report.message).toBe("x".repeat(500));
    expect(report.ok).toBe(false);
    expect(new TextEncoder().encode(JSON.stringify(report)).byteLength).toBeLessThan(16 * 1024);
  }
  expect(fields.message).toHaveLength(20 * 1024);
  expect(reports[4].message).toEqual(nonString);
  expect(reports[5].message).toBe(123);
  dom.window.close();
});

it("shares a 50-error limit across both error sources per load while preserving later swap evidence", () => {
  const source = readFileSync("../../crates/peitho-core/src/present_diagnostics.js", "utf8");
  for (const first of ["error", "unhandledrejection"]) {
    const dom = new JSDOM("<body></body>", { url: "http://localhost/present.html", runScripts: "outside-only" });
    const reports: Record<string, any>[] = [];
    dom.window.fetch = vi.fn(async (_url, options) => {
      reports.push(JSON.parse(options!.body as string));
      return {} as Response;
    });
    dom.window.eval(source);
    const error = () => dom.window.dispatchEvent(new dom.window.ErrorEvent("error", { message: "layout failed" }));
    const reject = () => {
      const event = new dom.window.Event("unhandledrejection");
      Object.defineProperty(event, "reason", { value: new Error("layout rejected") });
      dom.window.dispatchEvent(event);
    };
    const sources = first === "error" ? [error, reject] : [reject, error];
    for (let index = 0; index < 50; index++) sources[0]!();
    expect(reports.filter((report) => report.event === "error")).toHaveLength(50);
    expect(reports).toHaveLength(51); // Includes boot.
    sources[1]!();
    const marker = reports[51]!;
    expect(marker.event).toBe("errors-suppressed");
    expect(marker).not.toHaveProperty("message");
    expect(marker.pageId).toBe(reports[0]!.pageId);
    for (let index = 0; index < 100; index++) {
      error();
      reject();
    }
    expect(reports).toHaveLength(52);
    dom.window.__peithoDiagnostic!("swap-navigate", { to: "presenter-swapped" });
    dom.window.document.dispatchEvent(new dom.window.Event("visibilitychange"));
    dom.window.__peithoDiagnostic!("sync-error", { message: "sync still reports" });
    error();
    expect(reports.slice(52).map((report) => report.event)).toEqual(["swap-navigate", "visibilitychange", "sync-error"]);
    expect(reports.filter((report) => report.event === "errors-suppressed")).toHaveLength(1);
    dom.window.close();
  }
});
