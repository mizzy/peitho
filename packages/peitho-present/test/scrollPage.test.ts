import { afterEach, expect, it, vi } from "vitest";
import { initializeSlideCapture, installScrollPage, mountSlide, announceSlide, type SlideRecord } from "../src/scrollPage";
import { keyMap } from "../src/keyboard";
import { shadowMountedBacklog, type ShadowMountedDetail } from "../src/scripts";

const cleanups: Array<() => void> = [];
afterEach(() => {
  while (cleanups.length) cleanups.pop()!();
  vi.restoreAllMocks();
  vi.useRealTimers();
  document.body.replaceChildren();
  document.documentElement.removeAttribute("data-peitho-og-ready");
  document.documentElement.removeAttribute("data-peitho-og-error");
  delete (window as Window & { __peithoShadowRoots?: unknown }).__peithoShadowRoots;
});

function slideData(slides: ReadonlyArray<SlideRecord>): HTMLScriptElement {
  const data = document.createElement("script");
  data.type = "application/json";
  data.textContent = JSON.stringify(slides);
  document.body.append(data);
  return data;
}

it("mounts_scoped_scripts_after_backlog_and_announces_after_layout", () => {
  const container = document.createElement("div");
  document.body.append(container);
  const details: ShadowMountedDetail[] = [];
  const listener = (event: Event): void => {
    const detail = (event as CustomEvent<ShadowMountedDetail>).detail;
    expect(container.style.width).toBe("123px");
    details.push(detail);
  };
  document.addEventListener("peitho:shadow-mounted", listener);
  cleanups.push(() => document.removeEventListener("peitho:shadow-mounted", listener));
  const replace = Element.prototype.replaceWith;
  vi.spyOn(Element.prototype, "replaceWith").mockImplementation(function (this: Element, ...nodes) {
    expect(shadowMountedBacklog(window)).toEqual([]);
    replace.apply(this, nodes);
  });
  const mounted = mountSlide({
    key: "author-key", index: 7,
    html: '<section class="peitho-slide" data-slide-key="ignored"><script nonce="secret">const value = 1;</script><script type="application/json">{"value":"<data>"}</script></section>'
  }, container, document, window);
  expect(details).toEqual([]);
  container.style.width = "123px";
  announceSlide(mounted, window);
  const section = container.querySelector("section")!;
  expect(section.querySelector("script")!.textContent).toBe("(function () {\nconst value = 1;\n})();");
  expect(section.querySelector("script")!.nonce).toBe("secret");
  expect(section.querySelector('script[type="application/json"]')!.textContent).toBe('{"value":"<data>"}');
  expect(details).toEqual([{ root: section, key: "author-key", index: 7 }]);
  expect(shadowMountedBacklog(window)[0]).toBe(details[0]);
});

it("announces_only_sections_connected_after_layout", () => {
  const container = document.createElement("div");
  document.body.append(container);
  const mounted = mountSlide({ key: "removed", index: 3, html: '<section class="peitho-slide"></section>' },
    container, document, window);
  container.remove();
  announceSlide(mounted, window);
  expect(shadowMountedBacklog(window)).toEqual([]);
});

it("mounts_each_slide_once_and_reports_an_invalid_backlog", () => {
  const root = document.createElement("main");
  document.body.append(root);
  const slides = [0, 1].map((index) => ({ key: `key-${index}`, index,
    html: `<section class="peitho-slide" data-slide-key="key-${index}"><script>const repeated = 1;</script></section>` }));
  const page = installScrollPage({ root, slideData: slideData(slides), canvasWidth: 1600, canvasHeight: 900, document, window });
  cleanups.push(() => page.destroy());
  expect(root.querySelectorAll(".peitho-scroll-wrap")).toHaveLength(2);
  expect(shadowMountedBacklog(window)).toHaveLength(2);
  const sections = Array.from(root.querySelectorAll("section"));
  window.dispatchEvent(new Event("resize"));
  expect(Array.from(root.querySelectorAll("section"))).toEqual(sections);
  expect(shadowMountedBacklog(window)).toHaveLength(2);
  (window as Window & { __peithoShadowRoots?: unknown }).__peithoShadowRoots = "invalid";
  const failed = installScrollPage({ root, slideData: slideData(slides), canvasWidth: 1600, canvasHeight: 900, document, window });
  cleanups.push(() => failed.destroy());
  expect(root.textContent).toBe("window.__peithoShadowRoots must be an array");
});

it("renders_json_load_failures_as_visible_text", () => {
  const root = document.createElement("main");
  const slideData = document.createElement("script");
  slideData.type = "application/json";
  slideData.textContent = "invalid JSON";
  document.body.append(root, slideData);
  const page = installScrollPage({ root, slideData, canvasWidth: 1600, canvasHeight: 900, document, window });
  cleanups.push(() => page.destroy());
  expect(root.textContent).toMatch(/JSON/);
  expect(root.classList.contains("peitho-scroll-error")).toBe(true);
  expect(root.childElementCount).toBe(0);
});

it("mounts_all_slides_then_fits_once_before_ordered_announcements", () => {
  const root = document.createElement("main");
  document.body.append(root);
  const measuredScripts: string[][] = [];
  vi.spyOn(document.documentElement, "clientWidth", "get").mockImplementation(() => {
    measuredScripts.push(Array.from(root.querySelectorAll("script"), (script) => script.textContent!));
    return 1600;
  });
  vi.spyOn(window, "innerHeight", "get").mockReturnValue(900);
  const snapshots: Array<{ key: string; count: number; widths: string[] }> = [];
  const listener = (event: Event): void => {
    snapshots.push({ key: (event as CustomEvent<ShadowMountedDetail>).detail.key,
      count: root.querySelectorAll("section").length,
      widths: Array.from(root.querySelectorAll<HTMLElement>(".peitho-scroll-stage"), (stage) => stage.style.width) });
  };
  document.addEventListener("peitho:shadow-mounted", listener);
  cleanups.push(() => document.removeEventListener("peitho:shadow-mounted", listener));
  const slides = [0, 1].map((index) => ({ key: `key-${index}`, index,
    html: `<section class="peitho-slide"><script>const repeated = ${index};</script></section>` }));
  const page = installScrollPage({ root, slideData: slideData(slides), canvasWidth: 1600, canvasHeight: 900, document, window });
  cleanups.push(() => page.destroy());
  expect(measuredScripts).toEqual([["(function () {\nconst repeated = 0;\n})();", "(function () {\nconst repeated = 1;\n})();"]]);
  expect(snapshots).toEqual([
    { key: "key-0", count: 2, widths: ["1600px", "1600px"] },
    { key: "key-1", count: 2, widths: ["1600px", "1600px"] }
  ]);
});

function scrollPage(content = ""): {
  root: HTMLElement;
  wraps: HTMLElement[];
  scrolls: ReturnType<typeof vi.fn>[];
  tops: number[];
  destroy(): void;
} {
  vi.useFakeTimers();
  vi.spyOn(document.documentElement, "clientWidth", "get").mockReturnValue(1600);
  vi.spyOn(window, "innerHeight", "get").mockReturnValue(900);
  const root = document.createElement("main");
  document.body.append(root);
  const page = installScrollPage({ root, canvasWidth: 1600, canvasHeight: 900, document, window,
    slideData: slideData([0, 1, 2].map((index) => ({ key: `key-${index}`, index,
      html: `<section class="peitho-slide" data-slide-key="key-${index}">${content}</section>` }))) });
  cleanups.push(() => page.destroy());
  const wraps = Array.from(root.querySelectorAll<HTMLElement>(".peitho-scroll-wrap"));
  const tops = [0, 900, 1800];
  const scrolls = wraps.map((wrap, index) => {
    vi.spyOn(wrap, "getBoundingClientRect").mockImplementation(() => ({ top: tops[index] } as DOMRect));
    const scroll = vi.fn();
    wrap.scrollIntoView = scroll;
    return scroll;
  });
  return { root, wraps, scrolls, tops, destroy: page.destroy };
}

function key(value: string, target: EventTarget = document, init: KeyboardEventInit = {}): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { key: value, bubbles: true, composed: true, cancelable: true, ...init });
  target.dispatchEvent(event);
  return event;
}

it("rapid_next_uses_pending_target", () => {
  const { scrolls } = scrollPage();
  key("PageDown");
  document.dispatchEvent(new Event("scroll"));
  vi.advanceTimersByTime(149);
  key("PageDown");
  expect(scrolls.map((scroll) => scroll.mock.calls)).toEqual([
    [], [[{ behavior: "smooth", block: "start" }]], [[{ behavior: "smooth", block: "start" }]]
  ]);
});

it("reverses_pending_navigation_and_respects_boundaries", () => {
  const { scrolls, tops } = scrollPage();
  key("ArrowLeft");
  expect(scrolls.every((scroll) => scroll.mock.calls.length === 0)).toBe(true);
  key("ArrowRight");
  tops.splice(0, 3, -100, 800, 1700);
  key("ArrowLeft");
  expect(scrolls[0]).toHaveBeenCalledTimes(1);
  key("End");
  key("ArrowRight");
  expect(scrolls[2]).toHaveBeenCalledTimes(1);
  key("Home");
  expect(scrolls[0]).toHaveBeenCalledTimes(2);
});

it("scroll_idle_reconciles_geometry_and_previous_returns_to_current_top", () => {
  const { scrolls, tops } = scrollPage();
  key("End");
  tops.splice(0, 3, -1000, -100, 800);
  document.dispatchEvent(new Event("scroll"));
  vi.advanceTimersByTime(150);
  key("PageUp");
  expect(scrolls[1]).toHaveBeenCalledTimes(1);
  tops.splice(0, 3, -900, 0, 900);
  document.dispatchEvent(new Event("scroll"));
  vi.advanceTimersByTime(150);
  key("PageUp");
  expect(scrolls[0]).toHaveBeenCalledTimes(1);
  expect(shadowMountedBacklog(window)).toHaveLength(3);
});

it("debounces_scroll_idle_without_scrollend", () => {
  const { scrolls, tops } = scrollPage();
  key("End");
  tops.splice(0, 3, -100, 800, 1700);
  document.dispatchEvent(new Event("scroll"));
  vi.advanceTimersByTime(100);
  document.dispatchEvent(new Event("scroll"));
  vi.advanceTimersByTime(100);
  key("PageDown");
  expect(scrolls[1]).not.toHaveBeenCalled();
  vi.advanceTimersByTime(50);
  key("PageDown");
  expect(scrolls[1]).toHaveBeenCalledTimes(1);
});

it.each([-8, 0, 8])("aligned_idle_target_does_not_leave_pending_navigation (top=%s)", (top) => {
  const { scrolls, tops } = scrollPage();
  tops[0] = top;
  key("Home");
  expect(scrolls[0]).not.toHaveBeenCalled();
  tops.splice(0, 3, -900, 0, 900);
  key("ArrowRight");
  expect(scrolls[2]).toHaveBeenCalledTimes(1);
});

it.each([-8, 0, 8])("aligned_pending_target_cancels_inflight_scroll (top=%s)", (top) => {
  const { scrolls, tops } = scrollPage();
  key("ArrowRight");
  tops[0] = top;
  key("ArrowLeft");
  expect(scrolls[0]).toHaveBeenCalledExactlyOnceWith({ behavior: "smooth", block: "start" });
  tops.splice(0, 3, -900, 0, 900);
  key("ArrowRight");
  expect(scrolls[1]).toHaveBeenCalledTimes(2);
  expect(scrolls[2]).not.toHaveBeenCalled();
});

it("destroy_clears_scroll_idle_timer_and_listener", () => {
  const { destroy } = scrollPage();
  key("End");
  document.dispatchEvent(new Event("scroll"));
  expect(vi.getTimerCount()).toBe(1);
  destroy();
  expect(vi.getTimerCount()).toBe(0);
  document.dispatchEvent(new Event("scroll"));
  expect(vi.getTimerCount()).toBe(0);
});

it.each(Array.from(keyMap))("handles canonical key %s as %s", (value, target) => {
  const { scrolls, tops } = scrollPage();
  tops.splice(0, 3, -900, 0, 900);
  const event = key(value);
  expect(event.defaultPrevented).toBe(true);
  const expected = target === "first" || target === "prev" ? 0 : 2;
  expect(scrolls[expected]).toHaveBeenCalledTimes(1);
});

it.each([
  ["textarea", "ArrowRight", false], ["textarea", "PageDown", true],
  ['input type="text"', "PageUp", true], ['input type="text"', "Home", false],
  ['div contenteditable="true"', "PageDown", true],
  ['input type="range"', "ArrowRight", false], ['input type="range"', "Home", false],
  ['input type="range"', "PageDown", false], ['input type="radio"', "ArrowRight", false],
  ["button", " ", false], ["summary", " ", false], ['input type="checkbox"', " ", false]
])("uses shared ownership for %s / %s", (tag, value, handled) => {
  const { root, scrolls, tops } = scrollPage(`<${tag}></${tag.split(" ")[0]}>`);
  tops.splice(0, 3, -900, 0, 900);
  const event = key(value, root.querySelector("section")!.firstElementChild!);
  expect(event.defaultPrevented).toBe(handled);
  expect(scrolls.some((scroll) => scroll.mock.calls.length > 0)).toBe(handled);
});

it.each([
  { metaKey: true }, { ctrlKey: true }, { altKey: true },
  { isComposing: true }, { keyCode: 229 }
])("ignores chord and IME events %j", (init) => {
  const { scrolls } = scrollPage();
  expect(key("PageDown", document, init).defaultPrevented).toBe(false);
  expect(scrolls.every((scroll) => scroll.mock.calls.length === 0)).toBe(true);
});

it("ignores_prevented_events_removed_aliases_and_shifted_text_entry_page_keys", () => {
  const { root, scrolls } = scrollPage("<textarea></textarea>");
  const prevented = (event: Event): void => event.preventDefault();
  root.addEventListener("keydown", prevented);
  key("PageDown", root);
  root.removeEventListener("keydown", prevented);
  key("PageDown", root.querySelector("textarea")!, { shiftKey: true });
  for (const value of ["p", "Enter", "ArrowUp", "unmapped"]) {
    expect(key(value).defaultPrevented).toBe(false);
  }
  expect(scrolls.every((scroll) => scroll.mock.calls.length === 0)).toBe(true);
});

it("guards_clicks_using_composed_origin_selection_and_wrapper", () => {
  const { root, scrolls } = scrollPage('<button><span>control</span></button><div class="host"></div>');
  const click = (target: EventTarget, init: MouseEventInit = {}): void => {
    target.dispatchEvent(new MouseEvent("click", { bubbles: true, composed: true, cancelable: true, ...init }));
  };
  click(root.querySelector("button span")!);
  const shadow = root.querySelector(".host")!.attachShadow({ mode: "open" });
  shadow.innerHTML = '<a href="#target"><span>link</span></a><input type="text">';
  click(shadow.querySelector("span")!);
  key("PageDown", shadow.querySelector("input")!);
  expect(scrolls[1]).toHaveBeenCalledTimes(1);
  key("Home");
  const section = root.querySelector("section")!;
  for (const init of [{ button: 1 }, { metaKey: true }, { ctrlKey: true }, { shiftKey: true }, { altKey: true }]) click(section, init);
  click(document.body);
  const prevented = (event: Event): void => event.preventDefault();
  section.addEventListener("click", prevented);
  click(section);
  section.removeEventListener("click", prevented);
  vi.spyOn(window, "getSelection").mockReturnValue({ isCollapsed: false, toString: () => "selected" } as Selection);
  click(section);
  expect(scrolls[1]).toHaveBeenCalledTimes(1);
  vi.mocked(window.getSelection).mockReturnValue(null);
  click(shadow.host);
  expect(scrolls[1]).toHaveBeenCalledTimes(2);
});

it("drag_gestures_do_not_advance_the_scroll_page", () => {
  const { root, scrolls } = scrollPage();
  const section = root.querySelector("section")!;
  section.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, clientX: 10, clientY: 10 }));
  section.dispatchEvent(new MouseEvent("click", { bubbles: true, clientX: 16, clientY: 10 }));
  expect(scrolls[1]).not.toHaveBeenCalled();
  section.dispatchEvent(new MouseEvent("click", { bubbles: true, clientX: 16, clientY: 10 }));
  expect(scrolls[1]).toHaveBeenCalledTimes(1);
});

it("noncollapsed_selections_with_empty_text_do_not_advance", () => {
  const { root, scrolls } = scrollPage();
  vi.spyOn(window, "getSelection").mockReturnValue({ isCollapsed: false, toString: () => "" } as Selection);
  root.querySelector("section")!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  expect(scrolls[1]).not.toHaveBeenCalled();
});

it("fits_wide_and_tall_viewports_without_remounting_and_disposes_listeners", () => {
  const { root, wraps, scrolls, destroy } = scrollPage();
  expect(wraps[0].style.height).toBe("900px");
  expect(root.querySelector<HTMLElement>(".peitho-scroll-stage")!.style.width).toBe("1600px");
  const fit = root.querySelector<HTMLElement>(".peitho-scroll-fit")!;
  expect(fit.style.width).toBe("");
  expect(fit.style.transformOrigin).toBe("");
  const section = fit.firstElementChild;
  vi.mocked(Object.getOwnPropertyDescriptor(document.documentElement, "clientWidth")!.get!).mockReturnValue(800);
  vi.mocked(Object.getOwnPropertyDescriptor(window, "innerHeight")!.get!).mockReturnValue(1200);
  window.dispatchEvent(new Event("resize"));
  expect(wraps[0].style.height).toBe("1200px");
  expect(fit.style.transform).toBe("scale(0.5)");
  expect(root.querySelector<HTMLElement>(".peitho-scroll-stage")!.style.height).toBe("450px");
  vi.mocked(Object.getOwnPropertyDescriptor(document.documentElement, "clientWidth")!.get!).mockReturnValue(2400);
  vi.mocked(Object.getOwnPropertyDescriptor(window, "innerHeight")!.get!).mockReturnValue(450);
  window.dispatchEvent(new Event("resize"));
  expect(fit.style.transform).toBe("scale(0.5)");
  expect(wraps[0].style.height).toBe("450px");
  expect(fit.firstElementChild).toBe(section);
  expect(shadowMountedBacklog(window)).toHaveLength(3);
  destroy();
  key("PageDown");
  wraps[0].dispatchEvent(new MouseEvent("click", { bubbles: true }));
  vi.mocked(Object.getOwnPropertyDescriptor(window, "innerHeight")!.get!).mockReturnValue(999);
  window.dispatchEvent(new Event("resize"));
  expect(wraps[0].style.height).toBe("450px");
  expect(scrolls.every((scroll) => scroll.mock.calls.length === 0)).toBe(true);
});

function deferred(): { promise: Promise<void>; resolve(): void; reject(reason: Error): void } {
  let resolve!: () => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<void>((done, fail) => { resolve = done; reject = fail; });
  return { promise, resolve, reject };
}

function fonts(ready: Promise<unknown>): void {
  const previous = Object.getOwnPropertyDescriptor(document, "fonts");
  Object.defineProperty(document, "fonts", { configurable: true, value: { ready } });
  cleanups.push(() => {
    if (previous) Object.defineProperty(document, "fonts", previous);
    else Reflect.deleteProperty(document, "fonts");
  });
}

function captureOptions(content = ""): Parameters<typeof initializeSlideCapture>[0] {
  const root = document.createElement("div");
  document.body.append(root);
  return { root, slideData: slideData([{ key: "selected", index: 7,
    html: `<section class="peitho-slide" data-slide-key="selected">${content}</section>` }]),
    canvasWidth: 1600, width: 1280, document, window };
}

it("capture_waits_for_fonts_and_images", async () => {
  const font = deferred();
  fonts(font.promise);
  vi.spyOn(HTMLImageElement.prototype, "complete", "get").mockImplementation(function (this: HTMLImageElement) {
    return this.dataset.cached === "yes";
  });
  vi.spyOn(HTMLImageElement.prototype, "naturalWidth", "get").mockReturnValue(32);
  const options = captureOptions('<img data-cached="yes" src="cached.png"><img src="pending.gif">');
  const listener = (event: Event): void => {
    const detail = (event as CustomEvent<ShadowMountedDetail>).detail;
    expect(detail.index).toBe(7);
    expect((detail.root as HTMLElement).style.transform).toBe("scale(0.8)");
  };
  document.addEventListener("peitho:shadow-mounted", listener);
  cleanups.push(() => document.removeEventListener("peitho:shadow-mounted", listener));
  const ready = initializeSlideCapture(options);
  await Promise.resolve();
  expect(document.documentElement.hasAttribute("data-peitho-og-ready")).toBe(false);
  font.resolve();
  await Promise.resolve();
  expect(document.documentElement.hasAttribute("data-peitho-og-ready")).toBe(false);
  options.root.querySelectorAll("img")[1].dispatchEvent(new Event("load"));
  await ready;
  expect(document.documentElement.hasAttribute("data-peitho-og-ready")).toBe(true);
  expect(document.documentElement.hasAttribute("data-peitho-og-error")).toBe(false);
  expect(shadowMountedBacklog(window)).toHaveLength(1);
});

it("capture_ignores_images_without_a_requested_resource", async () => {
  fonts(Promise.resolve());
  await initializeSlideCapture(captureOptions('<img><img alt="placeholder">'));
  expect(document.documentElement.hasAttribute("data-peitho-og-ready")).toBe(true);
  expect(document.documentElement.hasAttribute("data-peitho-og-error")).toBe(false);
});

it("capture_checks_current_src_without_a_src_attribute", async () => {
  fonts(Promise.resolve());
  vi.spyOn(HTMLImageElement.prototype, "complete", "get").mockReturnValue(false);
  vi.spyOn(HTMLImageElement.prototype, "currentSrc", "get").mockReturnValue("https://assets.test/requested.png");
  const options = captureOptions('<img srcset="requested.png 1x">');
  const ready = initializeSlideCapture(options);
  await Promise.resolve();
  expect(document.documentElement.hasAttribute("data-peitho-og-ready")).toBe(false);
  options.root.querySelector("img")!.dispatchEvent(new Event("error"));
  await ready;
  expect(document.documentElement.getAttribute("data-peitho-og-error")).toContain("requested.png");
});

it.each([true, false])("capture_reports_image_failure_and_releases_wait (cached=%s)", async (cached) => {
  fonts(Promise.resolve());
  vi.spyOn(HTMLImageElement.prototype, "complete", "get").mockReturnValue(cached);
  vi.spyOn(HTMLImageElement.prototype, "naturalWidth", "get").mockReturnValue(0);
  const options = captureOptions('<img src="broken.png">');
  const ready = initializeSlideCapture(options);
  await Promise.resolve();
  options.root.querySelector("img")!.dispatchEvent(new Event("error"));
  await ready;
  expect(document.documentElement.hasAttribute("data-peitho-og-ready")).toBe(true);
  expect(document.documentElement.getAttribute("data-peitho-og-error"))
    .toBe(`Unable to load capture image: ${new URL("broken.png", document.baseURI).href}`);
});

it("capture_closes_the_image_complete_listener_race", async () => {
  fonts(Promise.resolve());
  vi.spyOn(HTMLImageElement.prototype, "complete", "get").mockReturnValueOnce(false).mockReturnValue(true);
  vi.spyOn(HTMLImageElement.prototype, "naturalWidth", "get").mockReturnValue(24);
  await initializeSlideCapture(captureOptions('<img src="racing.png">'));
  expect(document.documentElement.hasAttribute("data-peitho-og-ready")).toBe(true);
  expect(document.documentElement.hasAttribute("data-peitho-og-error")).toBe(false);
});

it("capture_waits_for_external_layout_scripts_before_fonts_and_images", async () => {
  fonts(Promise.resolve());
  const state = vi.spyOn(document, "readyState", "get").mockReturnValue("loading");
  const options = captureOptions('<script src="library.js"></script><script>const afterLibrary = true;</script>');
  const ready = initializeSlideCapture(options);
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(document.documentElement.hasAttribute("data-peitho-og-ready")).toBe(false);
  options.root.querySelector("script")!.dispatchEvent(new Event("load"));
  expect(options.root.querySelectorAll("script")[1].textContent).toContain("(function ()");
  state.mockReturnValue("complete");
  window.dispatchEvent(new Event("load"));
  await ready;
  expect(document.documentElement.hasAttribute("data-peitho-og-ready")).toBe(true);
});

it("capture_reports_external_script_load_failure", async () => {
  fonts(Promise.resolve());
  vi.spyOn(document, "readyState", "get").mockReturnValue("loading");
  const options = captureOptions('<script src="missing-library.js"></script>');
  const ready = initializeSlideCapture(options);
  await Promise.resolve();
  options.root.querySelector("script")!.dispatchEvent(new Event("error"));
  window.dispatchEvent(new Event("load"));
  await ready;
  expect(document.documentElement.hasAttribute("data-peitho-og-ready")).toBe(true);
  expect(document.documentElement.getAttribute("data-peitho-og-error")).toContain("missing-library.js");
});

it.each(["font", "mount", "script", "rejection"])("capture_signals_terminal_initialization_failure (%s)", async (failure) => {
  fonts(failure === "font" ? Promise.reject(new Error("font failed")) : Promise.resolve());
  const options = captureOptions();
  if (failure === "mount") {
    (window as Window & { __peithoShadowRoots?: unknown }).__peithoShadowRoots = "invalid";
  }
  const listener = (): void => {
    if (failure === "script") window.dispatchEvent(new ErrorEvent("error", { message: "layout failed" }));
    if (failure === "rejection") {
      const event = new Event("unhandledrejection");
      Object.defineProperty(event, "reason", { value: new Error("async layout failed") });
      window.dispatchEvent(event);
    }
  };
  document.addEventListener("peitho:shadow-mounted", listener);
  cleanups.push(() => document.removeEventListener("peitho:shadow-mounted", listener));
  await initializeSlideCapture(options);
  expect(document.documentElement.hasAttribute("data-peitho-og-ready")).toBe(true);
  const error = document.documentElement.getAttribute("data-peitho-og-error");
  expect(error).toMatch(failure === "mount" ? /__peithoShadowRoots/ : /failed/);
});
