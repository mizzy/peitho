import type { SyncResponse } from "../../../bindings/SyncResponse";
import type { SyncTimerSnapshot } from "../../../bindings/SyncTimerSnapshot";
import { swapRoute } from "./swap";
import { reportDiagnostic } from "./diagnostics";

// The rehearsal server grace period must remain longer than this client-side cap.
export const BEFORE_CLOSE_TIMEOUT_MS = 2_000;

export type BeforeCloseDetail = {
  waitUntil(promise: PromiseLike<unknown>): void;
};

export type TimerSyncState = { running: boolean; elapsedMs: number };
export type TimerSyncSnapshot = SyncTimerSnapshot;
export type TimerSyncMessage = { timer: TimerSyncState };
export type TimerReplaySyncMessage = { timer: TimerSyncSnapshot; nowMs: number };
export type SyncedSyncMessage = { synced: true };
export type SessionChangedSyncMessage = { sessionChanged: true };
export type PreviewViewSyncMessage = Pick<SyncResponse, "generation" | "session">;
type IndexSyncMessage = { index: number; step: number };

export type SyncMessage =
  | IndexSyncMessage
  | { swapped: boolean }
  | TimerSyncMessage
  | { close: true };

export type SyncChannel = {
  onmessage: ((event: SyncEvent) => void) | null;
  postMessage(message: SyncMessage): void;
  close(): void;
};

export type SyncChannelFactory = (name: string) => SyncChannel;

export type ServerSyncOptions = {
  url?: string;
  fetcher?: typeof fetch;
  retryMs?: number;
  setTimeoutFn?: Window["setTimeout"];
  clearTimeoutFn?: Window["clearTimeout"];
  AbortControllerCtor?: typeof AbortController;
};

export type SyncBridgeHooks = {
  closeWindow?: () => void;
  pathname?: () => string;
  navigate?: (url: string) => void;
  adoptTimerState?: (state: TimerSyncState) => void;
};

type SyncEvent = { data: unknown; diagnosticCause?: "handshake" | "message" | "replay" };

function syncError(message: string): void {
  console.error(message);
  reportDiagnostic("sync-error", { message });
}

type BufferedTimerReplay = {
  seq: number;
  data: TimerReplaySyncMessage;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

export function isCloseSyncMessage(value: unknown): value is { close: true } {
  return isRecord(value) && value.close === true;
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

export function isIndexSyncMessage(value: unknown): value is IndexSyncMessage {
  return isRecord(value) && isFiniteNumber(value.index) && isFiniteNumber(value.step);
}

export function isSwappedSyncMessage(value: unknown): value is { swapped: boolean } {
  return isRecord(value) && typeof value.swapped === "boolean";
}

export function isSyncedSyncMessage(value: unknown): value is SyncedSyncMessage {
  return isRecord(value) && value.synced === true;
}

export function isSessionChangedSyncMessage(value: unknown): value is SessionChangedSyncMessage {
  return isRecord(value) && value.sessionChanged === true;
}

function isNonNegativeFiniteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value) && value >= 0;
}

export function isTimerSyncMessage(value: unknown): value is TimerSyncMessage {
  return (
    isRecord(value) &&
    isRecord(value.timer) &&
    typeof value.timer.running === "boolean" &&
    isNonNegativeFiniteNumber(value.timer.elapsedMs)
  );
}

export function isTimerReplaySyncMessage(value: unknown): value is TimerReplaySyncMessage {
  return (
    isRecord(value) &&
    isRecord(value.timer) &&
    typeof value.timer.running === "boolean" &&
    isNonNegativeFiniteNumber(value.timer.elapsedMs) &&
    isNonNegativeFiniteNumber(value.timer.atMs) &&
    isNonNegativeFiniteNumber(value.nowMs)
  );
}

export function isGenerationSyncMessage(value: unknown): value is { generation: number } {
  return (
    isRecord(value) &&
    typeof value.generation === "number" &&
    Number.isFinite(value.generation)
  );
}

export function isPreviewViewSyncMessage(value: unknown): value is PreviewViewSyncMessage {
  return (
    isGenerationSyncMessage(value) &&
    "session" in value &&
    typeof value.session === "string"
  );
}

export function isBuildErrorSyncMessage(
  value: unknown
): value is { buildError: string | null } {
  return (
    isRecord(value) &&
    (typeof value.buildError === "string" || value.buildError === null)
  );
}

function serverIndexReplayMessage(
  value: Partial<SyncResponse>
): IndexSyncMessage | null {
  if (!isFiniteNumber(value.index)) return null;
  return {
    index: value.index,
    step: isFiniteNumber(value.step) ? value.step : 0
  };
}

function defaultChannelFactory(name: string): SyncChannel {
  const channel = new BroadcastChannel(name);
  let onmessage: ((event: SyncEvent) => void) | null = null;
  let syncedDelivered = false;
  const deliverSynced = (): void => {
    if (syncedDelivered || onmessage == null) return;
    syncedDelivered = true;
    onmessage({ data: { synced: true } });
  };
  queueMicrotask(deliverSynced);
  channel.onmessage = (event: MessageEvent): void => {
    onmessage?.({ data: event.data });
  };
  return {
    get onmessage() {
      return onmessage;
    },
    set onmessage(next) {
      onmessage = next;
      deliverSynced();
    },
    postMessage(message: SyncMessage): void {
      channel.postMessage(message);
    },
    close(): void {
      channel.close();
    }
  };
}

export function serverSyncChannelFactory(options: ServerSyncOptions = {}): SyncChannelFactory {
  const url = options.url ?? "/sync";
  const fetcher = options.fetcher ?? fetch.bind(globalThis);
  const retryMs = options.retryMs ?? 1000;
  const setTimeoutFn = options.setTimeoutFn ?? window.setTimeout.bind(window);
  const clearTimeoutFn = options.clearTimeoutFn ?? window.clearTimeout.bind(window);
  const AbortControllerCtor = options.AbortControllerCtor ?? AbortController;

  return () => {
    let onmessage: ((event: SyncEvent) => void) | null = null;
    let closed = false;
    let seq = 0;
    let synced = false;
    let session: string | null = null;
    let highestAckedPostSeq = 0;
    let pendingTimerPosts = 0;
    let bufferedTimerReplay: BufferedTimerReplay | null = null;
    let abortController: AbortController | null = null;
    let retryTimer: number | null = null;

    const flushBufferedTimerReplay = (): void => {
      if (closed || pendingTimerPosts > 0 || bufferedTimerReplay == null) return;
      const replay = bufferedTimerReplay;
      bufferedTimerReplay = null;
      if (replay.seq >= highestAckedPostSeq) {
        onmessage?.({ data: replay.data });
      }
    };

    const deliverReplayState = (
      body: Partial<SyncResponse>,
      options: { skipAbsoluteState?: boolean; deferTimerReplay?: boolean; diagnosticCause?: "handshake" } = {}
    ): void => {
      const skipAbsoluteState = options.skipAbsoluteState === true;
      const responseSeq = typeof body.seq === "number" && Number.isFinite(body.seq) ? body.seq : 0;
      if (isBuildErrorSyncMessage(body)) {
        onmessage?.({ data: { buildError: body.buildError } });
      }
      if (isTimerReplaySyncMessage(body)) {
        if (skipAbsoluteState) {
          bufferedTimerReplay = null;
        } else if (options.deferTimerReplay === true) {
          bufferedTimerReplay = {
            seq: responseSeq,
            data: { timer: body.timer, nowMs: body.nowMs }
          };
        } else {
          onmessage?.({ data: { timer: body.timer, nowMs: body.nowMs } });
        }
      }
      const indexReplay = serverIndexReplayMessage(body);
      if (!skipAbsoluteState && indexReplay !== null) {
        onmessage?.({ data: indexReplay });
      }
      if (!skipAbsoluteState && isSwappedSyncMessage(body)) {
        onmessage?.({ data: { swapped: body.swapped }, diagnosticCause: options.diagnosticCause ?? "replay" });
      }
      if (isPreviewViewSyncMessage(body)) {
        onmessage?.({
          data: { generation: body.generation, session: body.session }
        });
      }
    };

    const delay = (): Promise<void> =>
      new Promise((resolve) => {
        retryTimer = setTimeoutFn(() => {
          retryTimer = null;
          resolve();
        }, retryMs);
      });

    const handshake = async (): Promise<boolean> => {
      try {
        const response = await fetcher(url);
        if (closed) return false;
        if (!response.ok) {
          syncError(`Failed to start sync polling: ${response.status}`);
          await delay();
          return false;
        }
        const body = (await response.json()) as Partial<SyncResponse>;
        if (typeof body.seq !== "number") {
          syncError("Invalid peitho sync handshake");
          await delay();
          return false;
        }
        if (typeof body.session === "string") {
          if (session === null) {
            session = body.session;
          } else if (body.session !== session) {
            session = body.session;
            onmessage?.({ data: { sessionChanged: true } });
          }
        }
        reportDiagnostic("sync-handshake", { seq: body.seq, index: body.index, swapped: body.swapped });
        seq = body.seq;
        deliverReplayState(body, {
          diagnosticCause: "handshake",
          skipAbsoluteState: body.seq < highestAckedPostSeq,
          deferTimerReplay: pendingTimerPosts > 0
        });
        if (!synced) {
          synced = true;
          onmessage?.({ data: { synced: true } });
        }
        return true;
      } catch (error: unknown) {
        if (!closed) {
          syncError(`Failed to start sync polling: ${String(error)}`);
          await delay();
        }
        return false;
      }
    };

    const poll = async (): Promise<void> => {
      let needsHandshake = true;
      while (!closed) {
        while (!closed && needsHandshake && !(await handshake())) {
          continue;
        }
        if (closed) return;
        needsHandshake = false;
        abortController = new AbortControllerCtor();
        try {
          const response = await fetcher(`${url}?seq=${seq}`, {
            signal: abortController.signal
          });
          if (closed) return;
          if (response.status === 204) continue;
          if (!response.ok) {
            syncError(`Failed to poll sync message: ${response.status}`);
            await delay();
            continue;
          }
          const body = (await response.json()) as Partial<SyncResponse>;
          if (typeof body.seq !== "number" || !("message" in body)) {
            syncError("Invalid peitho server sync message");
            await delay();
            continue;
          }
          seq = body.seq;
          const skipAbsoluteState = body.seq < highestAckedPostSeq;
          if (body.message != null && !(skipAbsoluteState && isIndexSyncMessage(body.message))) {
            onmessage?.({ data: body.message });
          }
          deliverReplayState(body, {
            skipAbsoluteState,
            deferTimerReplay: pendingTimerPosts > 0
          });
        } catch (error: unknown) {
          if (!closed) {
            syncError(`Failed to poll sync message: ${String(error)}`);
            needsHandshake = true;
            await delay();
          }
        }
      }
    };
    void poll();

    return {
      get onmessage() {
        return onmessage;
      },
      set onmessage(next) {
        onmessage = next;
      },
      postMessage(message: SyncMessage): void {
        const postError = (error: string): void => {
          if (isSwappedSyncMessage(message)) {
            console.error(error);
            reportDiagnostic("swap-post", { ok: false, message: error });
          } else {
            syncError(error);
          }
        };
        const isTimerPost = isTimerSyncMessage(message);
        if (isTimerPost) pendingTimerPosts += 1;
        const completeTimerPost = (): void => {
          if (!isTimerPost) return;
          pendingTimerPosts = Math.max(0, pendingTimerPosts - 1);
          flushBufferedTimerReplay();
        };
        let request: Promise<Response>;
        try {
          request = fetcher(url, {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify(message),
            keepalive: true
          });
        } catch (error: unknown) {
          completeTimerPost();
          postError(`Failed to post sync message: ${String(error)}`);
          return;
        }
        void request
          .then(async (response) => {
            if (!response.ok) {
              postError(`Failed to post sync message: ${response.status}`);
              return;
            }
            if (isSwappedSyncMessage(message)) reportDiagnostic("swap-post", { ok: true });
            try {
              const body = (await response.json()) as Partial<{ seq: unknown }>;
              if (typeof body.seq === "number" && Number.isFinite(body.seq)) {
                highestAckedPostSeq = Math.max(highestAckedPostSeq, body.seq);
              }
            } catch (_error: unknown) {
              // Older dev servers returned 204; lack of an ack simply disables stale-replay filtering.
            }
          })
          .catch((error: unknown) => {
            postError(`Failed to post sync message: ${String(error)}`);
          })
          .finally(() => {
            completeTimerPost();
          });
      },
      close(): void {
        closed = true;
        abortController?.abort();
        if (retryTimer !== null) {
          clearTimeoutFn(retryTimer);
          retryTimer = null;
        }
      }
    };
  };
}

export function installSyncBridge(
  win: Window = window,
  channelFactory: SyncChannelFactory = defaultChannelFactory,
  bus: EventTarget = win,
  hooks: SyncBridgeHooks = {}
): () => void {
  const channel = channelFactory("peitho-sync");
  const closeWindow = hooks.closeWindow ?? (() => win.close());
  const pathname = hooks.pathname ?? (() => win.location.pathname);
  const navigate = hooks.navigate ?? ((url) => win.location.replace(url));
  let synced = false;
  let closeStarted = false;
  let closeTimeout: number | null = null;
  let destroyed = false;
  const navigationStateMessage = (detail: unknown): IndexSyncMessage | null => {
    if (!isRecord(detail) || !isFiniteNumber(detail.index) || !isFiniteNumber(detail.step)) {
      return null;
    }
    return { index: detail.index, step: detail.step };
  };
  const onNavigationStateChange = (event: Event): void => {
    const message = navigationStateMessage((event as CustomEvent).detail);
    if (message === null) {
      syncError("Invalid peitho navigation state event");
      return;
    }
    channel.postMessage(message);
  };
  const onCloseRequest = (): void => {
    channel.postMessage({ close: true });
  };
  const onSwapRequest = (): void => {
    const route = swapRoute(pathname());
    reportDiagnostic("swap-request", { routeKnown: route !== null, swapped: route === null ? null : !route.swapped });
    if (route == null) {
      syncError("peitho: swap unavailable on this route");
      return;
    }
    channel.postMessage({ swapped: !route.swapped });
  };
  const onTimerChange = (event: Event): void => {
    if (!synced) return;
    const detail = (event as CustomEvent<TimerSyncState>).detail;
    if (
      typeof detail?.running !== "boolean" ||
      !isNonNegativeFiniteNumber(detail.elapsedMs)
    ) {
      syncError("Invalid peitho:timerchange event");
      return;
    }
    channel.postMessage({
      timer: { running: detail.running, elapsedMs: Math.round(detail.elapsedMs) }
    });
  };
  const finishClose = (): void => {
    if (destroyed) return;
    if (closeTimeout !== null) {
      win.clearTimeout(closeTimeout);
      closeTimeout = null;
    }
    closeWindow();
  };
  const beginClose = (): void => {
    if (closeStarted || destroyed) return;
    closeStarted = true;
    const pending: PromiseLike<unknown>[] = [];
    let accepting = true;
    const detail: BeforeCloseDetail = {
      waitUntil(promise) {
        if (!accepting) {
          syncError("peitho:beforeclose waitUntil() called after event dispatch");
          return;
        }
        pending.push(promise);
      }
    };
    bus.dispatchEvent(new CustomEvent<BeforeCloseDetail>("peitho:beforeclose", { detail }));
    // Like ExtendableEvent, waitUntil registration ends when synchronous dispatch returns.
    accepting = false;
    if (pending.length === 0) {
      finishClose();
      return;
    }

    const timeout = new Promise<void>((resolve) => {
      closeTimeout = win.setTimeout(resolve, BEFORE_CLOSE_TIMEOUT_MS);
    });
    void Promise.race([Promise.allSettled(pending), timeout]).then(finishClose);
  };
  channel.onmessage = (event: SyncEvent): void => {
    const data = event.data;
    if (isSyncedSyncMessage(data)) {
      synced = true;
      return;
    }
    if (isCloseSyncMessage(data)) {
      beginClose();
      return;
    }
    if (isIndexSyncMessage(data)) {
      bus.dispatchEvent(
        new CustomEvent("peitho:navigate", {
          detail: { to: { index: data.index, step: data.step } }
        })
      );
      return;
    }
    if (isSwappedSyncMessage(data)) {
      const from = pathname();
      const route = swapRoute(from);
      if (route == null) {
        syncError("peitho: swap unavailable on this route");
        return;
      }
      if (data.swapped === route.swapped) return;
      reportDiagnostic("swap-navigate", { from, to: route.counterpart, cause: event.diagnosticCause ?? "message" });
      navigate(route.counterpart);
      return;
    }
    if (isPreviewViewSyncMessage(data)) {
      return;
    }
    if (isBuildErrorSyncMessage(data)) {
      return;
    }
    if (isSessionChangedSyncMessage(data)) {
      return;
    }
    if (isTimerReplaySyncMessage(data)) {
      if (hooks.adoptTimerState) {
        const serverElapsed =
          data.timer.elapsedMs +
          (data.timer.running ? Math.max(0, data.nowMs - data.timer.atMs) : 0);
        hooks.adoptTimerState({ running: data.timer.running, elapsedMs: serverElapsed });
      }
      return;
    }
    if (isTimerSyncMessage(data)) {
      return;
    }
    syncError("Invalid peitho sync message");
  };
  bus.addEventListener("peitho:slidechange", onNavigationStateChange);
  bus.addEventListener("peitho:stepchange", onNavigationStateChange);
  bus.addEventListener("peitho:closerequest", onCloseRequest);
  bus.addEventListener("peitho:swaprequest", onSwapRequest);
  bus.addEventListener("peitho:timerchange", onTimerChange);
  return () => {
    destroyed = true;
    if (closeTimeout !== null) {
      win.clearTimeout(closeTimeout);
      closeTimeout = null;
    }
    bus.removeEventListener("peitho:slidechange", onNavigationStateChange);
    bus.removeEventListener("peitho:stepchange", onNavigationStateChange);
    bus.removeEventListener("peitho:closerequest", onCloseRequest);
    bus.removeEventListener("peitho:swaprequest", onSwapRequest);
    bus.removeEventListener("peitho:timerchange", onTimerChange);
    channel.onmessage = null;
    channel.close();
  };
}
