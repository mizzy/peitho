type ImagesReadyOptions = {
  errorMessage(src: string): string;
  timeout?: { ms: number; errorMessage(src: string): string };
};

export function waitForImages(
  root: ParentNode,
  cleanups: Array<() => void>,
  options: ImagesReadyOptions
): Promise<void[]> {
  return Promise.all(Array.from(root.querySelectorAll("img"), (image) => new Promise<void>((resolve, reject) => {
    if (!image.hasAttribute("src") && !image.currentSrc) {
      resolve();
      return;
    }
    let settled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const cleanup = (): void => {
      clearTimeout(timer);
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
    const failed = (): void => finish(new Error(options.errorMessage(image.currentSrc || image.src)));
    const checkComplete = (): void => {
      if (!image.complete) return;
      if (image.naturalWidth > 0) loaded();
      else failed();
    };
    if (image.complete) { checkComplete(); return; }
    image.addEventListener("load", loaded);
    image.addEventListener("error", failed);
    cleanups.push(cleanup);
    const timeout = options.timeout;
    if (timeout) {
      timer = setTimeout(() => {
        finish(new Error(timeout.errorMessage(image.currentSrc || image.src)));
      }, timeout.ms);
    }
    checkComplete();
  })));
}
