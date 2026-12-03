(() => {
  const root = document.documentElement;
  const ERROR = "data-peitho-pptx-error";
  const READY = "data-peitho-pptx-ready";
  const fail = (error) => {
    if (!root.hasAttribute(ERROR)) {
      root.setAttribute(ERROR, error instanceof Error ? error.message : String(error));
    }
    root.removeAttribute(READY);
  };
  window.addEventListener("error", (event) => {
    const target = event.target;
    fail(event.error ?? event.message ?? `Unable to load ${target?.src ?? target?.href ?? target?.tagName ?? "resource"}`);
  }, true);
  window.addEventListener("unhandledrejection", (event) => fail(event.reason));
  try {
__PEITHO_VIEWER_JS__
    PeithoViewer.shadowMountedBacklog(window);
    document.addEventListener("DOMContentLoaded", () => {
      try {
        if (root.hasAttribute(ERROR)) return;
        const slides = __PEITHO_PPTX_SLIDES__;
        PeithoViewer.announceParsedSlides(document, window, slides);
        if (root.hasAttribute(ERROR)) return;
__PEITHO_PPTX_EXPAND__
__PEITHO_MEASURE_JS__
        const assertReady = () => {
          if (root.hasAttribute(ERROR)) throw new Error(root.getAttribute(ERROR));
          if (!root.hasAttribute(READY)) throw new Error("PPTX measurement document is not ready");
        };
        // CDP: const api = document[Symbol.for("peitho.pptx.measure")];
        // await api({ timeoutMs: 30000 }) -> measurement JSON string (unchanged).
        // api.isolateRaster({ key, step, fragment }) -> {key,step,fragment,clip} JSON;
        // capture PNG with a transparent CDP canvas, then api.restoreRaster() -> null.
        // api.prepareBackground({ key, step }) -> {key,step,clip,diagnostics} JSON.
        // Clips use document CSS pixels: {x,y,width,height}. Capture at scale 2.
        // All raster captures/restores precede any background preparation. Once
        // background preparation starts, measure/isolate/restore refuse forever.
        // Other pages may still prepare backgrounds; discard this document last.
        Object.defineProperty(document, Symbol.for("peitho.pptx.measure"), {
          value: Object.assign(async (options = {}) => {
            assertReady();
            return PeithoPptxMeasure.measurePptx(document, options);
          }, {
            isolateRaster: (fragment) => {
              assertReady();
              return PeithoPptxMeasure.isolatePptxRaster(document, fragment);
            },
            restoreRaster: () => {
              assertReady();
              return PeithoPptxMeasure.restorePptxRaster(document);
            },
            prepareBackground: (page) => {
              assertReady();
              return PeithoPptxMeasure.preparePptxBackground(document, page);
            }
          })
        });
        if (!root.hasAttribute(ERROR)) root.setAttribute(READY, "true");
      } catch (error) {
        fail(error);
        throw error;
      }
    }, { once: true });
  } catch (error) {
    fail(error);
    throw error;
  }
})();
