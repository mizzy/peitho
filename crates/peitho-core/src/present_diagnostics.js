(function () {
  try {
    const started = performance.now();
    const pageId = Math.random().toString(36).slice(2) + Date.now().toString(36);
    let errorCount = 0;
    const emit = window.__peithoDiagnostic = function (event, fields) {
      try {
        if (event === 'error') {
          if (errorCount > 50) return;
          if (++errorCount === 51) {
            event = 'errors-suppressed';
            fields = undefined;
          }
        }
        const report = Object.assign({}, fields, {
          event,
          page: location.pathname,
          pageId,
          sinceLoadMs: Math.round(performance.now() - started),
          window: {
            screenX: window.screenX,
            screenY: window.screenY,
            outerWidth: window.outerWidth,
            outerHeight: window.outerHeight,
            innerWidth: window.innerWidth,
            innerHeight: window.innerHeight,
            devicePixelRatio: window.devicePixelRatio,
            visibilityState: document.visibilityState,
            hasFocus: document.hasFocus(),
            fullscreen: !!document.fullscreenElement,
            screen: {
              width: screen.width,
              height: screen.height,
              availLeft: screen.availLeft || 0,
              availTop: screen.availTop || 0,
              availWidth: screen.availWidth,
              availHeight: screen.availHeight
            }
          }
        });
        if (typeof report.message === 'string') report.message = report.message.slice(0, 500);
        fetch('/diagnostics', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          keepalive: event === 'pagehide' || event === 'swap-navigate',
          body: JSON.stringify(report)
        }).catch(function () {});
      } catch (_) {}
    };
    window.addEventListener('error', function (error) {
      try {
        const target = error.target;
        const message = error.message || ('Failed to load ' + (target && (target.src || target.href) || 'resource'));
        emit('error', { message: String(message) });
      } catch (_) {}
    }, true);
    window.addEventListener('unhandledrejection', function (error) {
      try {
        emit('error', { message: String(error.reason && error.reason.message || error.reason) });
      } catch (_) {}
    });
    ['visibilitychange', 'fullscreenchange'].forEach(function (event) {
      document.addEventListener(event, function () { emit(event); });
    });
    window.addEventListener('pagehide', function () { emit('pagehide'); });
    emit('boot');
  } catch (_) {}
})();
