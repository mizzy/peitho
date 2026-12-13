declare global {
  interface Window {
    __peithoDiagnostic?: (event: string, fields?: Record<string, unknown>) => void;
  }
}

export function reportDiagnostic(event: string, fields: Record<string, unknown> = {}): void {
  try {
    window.__peithoDiagnostic?.(event, fields);
  } catch (_) {}
}
