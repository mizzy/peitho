(() => {
  const root = document.documentElement;
  const ERROR = "data-peitho-export-error";
  const READY = "data-peitho-export-ready";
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
        const slides = __PEITHO_EXPORT_SLIDES__;
        PeithoViewer.announceParsedSlides(document, window, slides);
        if (root.hasAttribute(ERROR)) return;
__PEITHO_EXPORT_EXPAND__
__PEITHO_EXPORT_MEASURE_JS__
        const assertReady = () => {
          if (root.hasAttribute(ERROR)) throw new Error(root.getAttribute(ERROR));
          if (!root.hasAttribute(READY)) throw new Error("export measurement document is not ready");
        };
        // CDP: const api = document[Symbol.for("peitho.export.measure")];
        // await api({ timeoutMs: 30000, quietPeriodMs: 500 }) -> measurement JSON string (unchanged).
        // api.isolateRaster({ key, step, fragment }) -> {key,step,fragment,clip,rect,overflow} JSON;
        // capture PNG with a transparent CDP canvas, then api.restoreRaster() -> null.
        // api.prepareBackground({ key, step }) -> {key,step,clip,diagnostics} JSON.
        // Clips use document CSS pixels: {x,y,width,height}. Capture at scale 2.
        // Raster rect is the unsnapped measured fragment border box in document coordinates.
        // Capture/place the PNG at clip: root + descendant element/text-range bounds,
        // snapped outward to whole CSS pixels (floor x/y, ceil right/bottom),
        // then intersected with the slide. Retained root decoration adds no outsets.
        // clip may differ from rect; subtract the background page clip origin for
        // slide-relative picture placement, and keep rect for root-decoration/layout.
        // overflow reports the unsnapped visible descendant union (hidden and reveal-hidden
        // content excluded) and each root's scroll/client size. Root compositing
        // effects stay in the raster; only its box decoration stays in the background.
        // Raster-root generated content belongs to the background; descendant
        // generated content belongs to the raster. Number attributes remain intact;
        // only a measured page-number pseudo transfers. Transitions stay disabled
        // after restore. Infinite CSS animations on the default document timeline
        // are pinned at local time zero; finite animations and authored delays remain.
        // Diagnostics are per fragment/kind; optional detail explains the note.
        // clip-text keeps background glyph pixels; generated-decoration reports
        // omitted propagated underline/strike segments under retained generated text.
        // All raster captures/restores precede any background preparation. Once
        // background preparation starts, measure/isolate/restore refuse forever.
        // Other pages may still prepare backgrounds; discard this document last.
        Object.defineProperty(document, Symbol.for("peitho.export.measure"), {
          value: Object.assign(async (options) => {
            assertReady();
            if (options === undefined) {
              throw new Error("Invalid export measurement quietPeriodMs: expected a finite number greater than 0");
            }
            return PeithoExportMeasure.measureExport(document, options);
          }, {
            isolateRaster: (fragment) => {
              assertReady();
              return PeithoExportMeasure.isolateExportRaster(document, fragment);
            },
            restoreRaster: () => {
              assertReady();
              return PeithoExportMeasure.restoreExportRaster(document);
            },
            prepareBackground: (page) => {
              assertReady();
              return PeithoExportMeasure.prepareExportBackground(document, page);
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
