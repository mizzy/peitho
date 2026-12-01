// jsdom never executes scripts because vitest does not opt into runScripts: "dangerously";
// these tests are structural only, and real execution is covered by the real-Chrome
// checklist in docs/plans/2026-09-23-layout-scripts.md.

import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { mountPresentShell } from "../src/index";
import type { PresentShell } from "../src/index";

function okJson(value: unknown): Response {
  return { ok: true, status: 200, json: async () => value } as Response;
}

function okText(value: string): Response {
  return { ok: true, status: 200, text: async () => value } as Response;
}

const manifest = {
  version: 1,
  peithoVersion: "0.1.0",
  title: "Demo",
  slideCount: 1,
  plannedDurationMs: null,
  aspectRatio: "16:9",
  canvasWidth: 1280,
  canvasHeight: 720,
  sections: [],
  slides: [
    {
      index: 0,
      key: "intro",
      src: "slides/000-intro.html",
      hasNotes: false,
      skip: false,
      revealSteps: 0,
      text: { title: "", body: "", code: "" }
    }
  ]
};

const deckCss = ".slot-title { color: rebeccapurple; }";
const mountedShells: PresentShell[] = [];

beforeEach(() => {
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
    (() => null) as HTMLCanvasElement["getContext"]
  );
});

afterEach(() => {
  while (mountedShells.length > 0) {
    mountedShells.pop()?.destroy();
  }
  vi.restoreAllMocks();
});

function fetcherFor(html: string): typeof fetch {
  return vi.fn(async (url: string) => {
    if (url === "manifest.json") return okJson(manifest);
    if (url === "peitho.css") return okText(deckCss);
    if (url === "fontscope.css") return okText("");
    if (url === "slides/000-intro.html") return okText(html);
    throw new Error(`unexpected ${url}`);
  }) as unknown as typeof fetch;
}

async function mountForTest(
  root: HTMLElement,
  html: string,
  options: { inertSlides?: boolean } = {}
): Promise<void> {
  const shell = await mountPresentShell({
    root,
    fetcher: fetcherFor(html),
    window,
    document,
    inertSlides: options.inertSlides
  });
  mountedShells.push(shell);
}

it("starts all slide fetches before earlier ones resolve and mounts in manifest order", async () => {
  const slides = ["intro", "middle", "end"].map((key, index) => ({
    ...manifest.slides[0]!,
    index,
    key,
    src: `slides/${key}.html`
  }));
  const pending = new Map<string, (response: Response) => void>();
  const fetcher = vi.fn(async (url: string) => {
    if (url === "manifest.json") return okJson({ ...manifest, slideCount: 3, slides });
    if (url === "peitho.css") return okText(deckCss);
    if (url === "fontscope.css") return okText("");
    return new Promise<Response>((resolve) => {
      pending.set(url, resolve);
    });
  }) as unknown as typeof fetch;
  const root = document.createElement("main");
  const mounting = mountPresentShell({ root, fetcher, window, document }).then((shell) => {
    mountedShells.push(shell);
    return shell;
  });

  try {
    await vi.waitFor(() => expect([...pending.keys()]).toEqual(slides.map((slide) => slide.src)));
    for (const slide of [...slides].reverse()) {
      pending.get(slide.src)!(okText(`<section>${slide.key}</section>`));
    }
    await mounting;
    expect(Array.from(
      root.querySelectorAll<HTMLElement>("[data-slide-key]"),
      (host) => host.dataset.slideKey
    )).toEqual(["intro", "middle", "end"]);
  } finally {
    // Also release serial fetches when this regression fails against the old loader.
    for (const slide of slides) {
      await vi.waitFor(() => expect(pending.has(slide.src)).toBe(true));
      pending.get(slide.src)!(okText(`<section>${slide.key}</section>`));
    }
    await mounting;
  }
});

it("layout_script_is_re_created_so_it_can_execute", async () => {
  const root = document.createElement("main");
  await mountForTest(root, "<section><script>let n = 0</script></section>");

  const host = root.querySelector<HTMLElement>('[data-slide-key="intro"]');
  const shadow = host?.shadowRoot;
  expect(shadow).not.toBeNull();
  expect(shadow?.querySelectorAll("script")).toHaveLength(1);
  expect(shadow?.querySelector("script")?.textContent).toBe(
    "(function () {\nlet n = 0\n})();"
  );
});

it("keeps audience slide hosts interactive by default", async () => {
  const root = document.createElement("main");
  await mountForTest(root, "<section><button>Run</button></section>");

  const host = root.querySelector<HTMLElement>('[data-slide-key="intro"]');
  expect(host?.hasAttribute("inert")).toBe(false);
});

it("makes opted-in slide hosts inert while still re-creating scripts", async () => {
  const root = document.createElement("main");
  await mountForTest(
    root,
    "<section><button>Run</button><script>let n = 0</script></section>",
    { inertSlides: true }
  );

  const host = root.querySelector<HTMLElement>('[data-slide-key="intro"]');
  expect(host?.hasAttribute("inert")).toBe(true);
  expect(host?.shadowRoot?.querySelector("script")?.textContent).toBe(
    "(function () {\nlet n = 0\n})();"
  );
});

it("deck_without_a_script_builds_an_unchanged_shadow_root", async () => {
  const html = "<section><h1>Intro</h1><!-- note --><p>Body <em>x</em></p></section>";
  const root = document.createElement("main");
  await mountForTest(root, html);

  const host = root.querySelector<HTMLElement>('[data-slide-key="intro"]');
  const shadow = host?.shadowRoot;
  expect(shadow).not.toBeNull();

  const styles = Array.from(shadow?.querySelectorAll("style") ?? []);
  expect(styles).toHaveLength(3);
  expect(styles[0]?.textContent).toBe(":host{color-scheme:light !important}");
  expect(styles[1]?.textContent).toBe(deckCss);
  const expected = document.createElement("div");
  for (const mountedStyle of styles) {
    const style = document.createElement("style");
    style.textContent = mountedStyle.textContent;
    expected.appendChild(style);
  }
  const template = document.createElement("template");
  template.innerHTML = html;
  expected.appendChild(template.content.cloneNode(true));

  expect(shadow?.innerHTML).toBe(expected.innerHTML);
});
