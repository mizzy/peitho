import { announceShadowMounted, executeInlineScripts, shadowMountedBacklog } from "./scripts";
import { keyBelongsToTarget } from "./interactiveTarget";
import { createClickNavigationGuard } from "./clickNavigationGuard";
import { hasChordModifier, isComposingKey, keyMap } from "./keyboard";

export type SlideRecord = { key: string; index: number; html: string };
type SurfaceOptions = {
  root: HTMLElement;
  canvasWidth: number;
  document: Document;
  window: Window;
};
type SlideInput = { slides: ReadonlyArray<SlideRecord> } | { slideData: HTMLElement };
type PageOptions = SurfaceOptions & SlideInput & { canvasHeight: number };
type CaptureOptions = SurfaceOptions & SlideInput & { width: number };
type MountedSlide = { entry: SlideRecord; sections: HTMLElement[] };

function readSlides(input: SlideInput): ReadonlyArray<SlideRecord> {
  return "slides" in input ? input.slides : JSON.parse(input.slideData.textContent ?? "");
}

export function mountSlide(
  entry: SlideRecord,
  container: HTMLElement,
  doc: Document,
  win: Window
): MountedSlide {
  shadowMountedBacklog(win);
  container.innerHTML = entry.html;
  const sections = Array.from(container.querySelectorAll<HTMLElement>(".peitho-slide"));
  executeInlineScripts(container, doc);
  return { entry, sections };
}

export function announceSlide({ entry, sections }: MountedSlide, win: Window): void {
  for (const section of sections) {
    if (!section.isConnected) continue;
    announceShadowMounted(section, { root: section, key: entry.key, index: entry.index }, win);
  }
}

export function installScrollPage(options: PageOptions): { destroy(): void } {
  try {
    return mountScrollPage(options, readSlides(options));
  } catch (error) {
    options.root.textContent = error instanceof Error ? error.message : String(error);
    options.root.classList.add("peitho-scroll-error");
    return { destroy: () => {} };
  }
}

function mountScrollPage(options: PageOptions, slides: ReadonlyArray<SlideRecord>): { destroy(): void } {
  const { root, canvasWidth, canvasHeight, document: doc, window: win } = options;
  shadowMountedBacklog(win);
  const wraps: HTMLElement[] = [];
  const mounted: MountedSlide[] = [];
  const fit = (): void => {
    const width = doc.documentElement.clientWidth;
    const height = win.innerHeight;
    const scale = Math.min(width / canvasWidth, height / canvasHeight);
    for (const wrap of wraps) {
      const stage = wrap.firstElementChild as HTMLElement;
      const fitted = stage.firstElementChild as HTMLElement;
      wrap.style.height = `${height}px`;
      stage.style.width = `${canvasWidth * scale}px`;
      stage.style.height = `${canvasHeight * scale}px`;
      fitted.style.transform = `scale(${scale})`;
    }
  };
  for (const entry of slides) {
    const wrap = doc.createElement("div");
    wrap.className = "peitho-scroll-wrap";
    const stage = doc.createElement("div");
    stage.className = "peitho-scroll-stage";
    const fitted = doc.createElement("div");
    fitted.className = "peitho-scroll-fit";
    stage.append(fitted);
    wrap.append(stage);
    root.append(wrap);
    wraps.push(wrap);
    mounted.push(mountSlide(entry, fitted, doc, win));
  }
  fit();
  for (const slide of mounted) announceSlide(slide, win);
  const clickGuard = createClickNavigationGuard({ target: root, window: win });
  let pendingTarget: number | null = null;
  let scrollIdleTimer: number | undefined;
  const currentFromGeometry = (): number => {
    let current = 0;
    wraps.forEach((wrap, index) => {
      if (wrap.getBoundingClientRect().top <= 8) current = index;
    });
    return current;
  };
  const go = (index: number): void => {
    if (index < 0 || index >= wraps.length) return;
    const wrap = wraps[index]!;
    if (Math.abs(wrap.getBoundingClientRect().top) <= 8) {
      pendingTarget = null;
      return;
    }
    pendingTarget = index;
    wrap.scrollIntoView({ behavior: "smooth", block: "start" });
  };
  const navigate = (to: unknown): void => {
    if (wraps.length === 0) return;
    const current = pendingTarget ?? currentFromGeometry();
    if (to === "next") go(current + 1);
    else if (to === "prev") {
      const pastTop = pendingTarget === null && wraps[current]!.getBoundingClientRect().top < -8;
      go(pastTop ? current : current - 1);
    } else if (to === "first") go(0);
    else if (to === "last") go(wraps.length - 1);
  };
  const onKeyDown = (event: KeyboardEvent): void => {
    if (hasChordModifier(event)) return;
    if (keyBelongsToTarget(event)) return;
    if (isComposingKey(event) || event.defaultPrevented) return;
    const to = keyMap.get(event.key);
    if (to === undefined) return;
    event.preventDefault();
    navigate(to);
  };
  const onClick = (event: MouseEvent): void => {
    if (event.button !== 0 || event.defaultPrevented) return;
    if (hasChordModifier(event) || event.shiftKey) return;
    const path = event.composedPath();
    if (!wraps.some((wrap) => path.includes(wrap))) return;
    if (clickGuard.shouldIgnoreClick(event)) return;
    navigate("next");
  };
  const onScroll = (): void => {
    win.clearTimeout(scrollIdleTimer);
    scrollIdleTimer = win.setTimeout(() => {
      pendingTarget = null;
      scrollIdleTimer = undefined;
    }, 150);
  };
  doc.addEventListener("keydown", onKeyDown);
  doc.addEventListener("click", onClick);
  doc.addEventListener("scroll", onScroll, { passive: true });
  win.addEventListener("resize", fit);
  return { destroy: () => {
    clickGuard.destroy();
    doc.removeEventListener("keydown", onKeyDown);
    doc.removeEventListener("click", onClick);
    doc.removeEventListener("scroll", onScroll);
    win.clearTimeout(scrollIdleTimer);
    win.removeEventListener("resize", fit);
  } };
}

function waitForImages(root: HTMLElement, cleanups: Array<() => void>): Promise<void[]> {
  return Promise.all(Array.from(root.querySelectorAll("img"), (image) => new Promise<void>((resolve, reject) => {
    if (!image.hasAttribute("src") && !image.currentSrc) {
      resolve();
      return;
    }
    let settled = false;
    const cleanup = (): void => {
      image.removeEventListener("load", loaded);
      image.removeEventListener("error", failed);
    };
    const finish = (error?: Error): void => {
      if (settled) return;
      settled = true;
      cleanup();
      if (error) reject(error);
      else resolve();
    };
    const loaded = (): void => finish();
    const failed = (): void => finish(new Error(`Unable to load capture image: ${image.currentSrc || image.src}`));
    const checkComplete = (): void => {
      if (!image.complete) return;
      if (image.naturalWidth > 0) loaded();
      else failed();
    };
    if (image.complete) { checkComplete(); return; }
    image.addEventListener("load", loaded);
    image.addEventListener("error", failed);
    cleanups.push(cleanup);
    checkComplete();
  })));
}

export async function initializeSlideCapture(options: CaptureOptions): Promise<void> {
  const { root, canvasWidth, width, document: doc, window: win } = options;
  const cleanups: Array<() => void> = [];
  let failInitialization!: (reason: unknown) => void;
  const failure = new Promise<never>((_, reject) => { failInitialization = reject; });
  const onError = (event: ErrorEvent): void => {
    if (event.target instanceof Element && event.target.localName === "script") {
      const script = event.target;
      const source = script.getAttribute("src");
      failInitialization(new Error(`Unable to load capture script: ${source}`));
      return;
    }
    if (!(event instanceof ErrorEvent)) return;
    failInitialization(event.error ?? new Error(event.message || "Slide initialization failed"));
  };
  const onRejection = (event: PromiseRejectionEvent): void => failInitialization(event.reason);
  win.addEventListener("error", onError, true);
  win.addEventListener("unhandledrejection", onRejection);
  try {
    await Promise.race([
      Promise.resolve().then(async () => {
        const slides = readSlides(options);
        if (slides.length !== 1) throw new Error("Slide capture requires exactly one slide record");
        const mounted = mountSlide(slides[0]!, root, doc, win);
        for (const section of mounted.sections) {
          section.style.transform = `scale(${width / canvasWidth})`;
          section.style.transformOrigin = "top left";
        }
        announceSlide(mounted, win);
        if (doc.readyState !== "complete") {
          await new Promise<void>((resolve) => {
            const loaded = (): void => { win.removeEventListener("load", loaded); resolve(); };
            win.addEventListener("load", loaded, { once: true });
            cleanups.push(() => win.removeEventListener("load", loaded));
            if (doc.readyState === "complete") loaded();
          });
        }
        // Force layout so newly mounted text starts its font loads before reading fonts.ready.
        root.getBoundingClientRect();
        await Promise.all([doc.fonts.ready, waitForImages(root, cleanups)]);
      }),
      failure
    ]);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    root.textContent = message;
    doc.documentElement.setAttribute("data-peitho-og-error", message);
  } finally {
    win.removeEventListener("error", onError, true);
    win.removeEventListener("unhandledrejection", onRejection);
    for (const cleanup of cleanups) cleanup();
    doc.documentElement.setAttribute("data-peitho-og-ready", "");
  }
}
