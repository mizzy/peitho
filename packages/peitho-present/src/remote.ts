import type { Manifest } from "../../../bindings/Manifest";
import type { Notes } from "../../../bindings/Notes";
import { hasChordModifier } from "./keyboard";
import { sectionIndexForSlide } from "./sections";
import {
  mountPresentShell as defaultMountPresentShell,
  type PresentShell,
  type ShellOptions,
  type TimerControlDetail
} from "./shell";
import {
  indexAtProgress,
  initialSlideIndex,
  presentedBefore,
  presentedCount,
  slideProgress
} from "./skipnav";
import { clampStep, resolveStepTarget, revealStepCount } from "./stepnav";
import {
  isBuildErrorSyncMessage,
  isCloseSyncMessage,
  isIndexSyncMessage,
  isPreviewViewSyncMessage,
  isSessionChangedSyncMessage,
  isSyncedSyncMessage,
  isSwappedSyncMessage,
  isTimerReplaySyncMessage,
  isTimerSyncMessage,
  serverSyncChannelFactory,
  type SyncChannelFactory
} from "./sync";
import { clamp01, formatMinuteSeconds, isOverrun, isValidDurationMs } from "./timeTracker";

export { mountPresentShell } from "./shell";
export { serverSyncChannelFactory } from "./sync";

type RemoteSlide = {
  key: string;
  skip: boolean;
  title: string;
  revealSteps: number;
};

type RemotePosition = { index: number; step: number };

type RemoteTimerAnchor = {
  running: boolean;
  elapsedMs: number;
  receivedAtMs: number;
};

type TimerVisualState = "stopped" | "running" | "paused";
export type PointerMode = "off" | "pointer";
export type PointerModeChangeDetail = { mode: PointerMode };
export type PointerMoveDetail = { x: number; y: number };
/**
 * Chase-bar scrub request from the remote controls. `ratio` is the finger's
 * horizontal position on the bar in [0, 1]; only the controller turns it into
 * a slide and only `commit` moves the deck.
 */
export type ScrubDetail = { phase: "move" | "commit"; ratio: number } | { phase: "cancel" };

type RemoteViewState =
  | { kind: "loading" }
  | { kind: "active"; synced: true }
  | { kind: "ended" };

const isReadOnly = (state: RemoteViewState): state is { kind: "ended" } =>
  state.kind === "ended";
const canInteract = (state: RemoteViewState): state is { kind: "active"; synced: true } =>
  state.kind === "active";

type RemoteRowElement = HTMLElement & { readonly __peithoDimmable: true };

type RemoteRow =
  | { kind: "dimmable"; element: RemoteRowElement }
  | { kind: "actions"; element: HTMLElement };

export type RemotePaceState =
  | { kind: "ahead" | "behind" | "onpace" | "overrun"; label: string }
  | { kind: "paused"; label: "Paused" };

export type RemoteView = {
  manifest: Manifest | null;
  currentIndex: number | null;
  destroy(): void;
};

export type RemoteViewOptions = {
  root: HTMLElement;
  manifestUrl?: string;
  notesUrl?: string;
  fetcher?: typeof fetch;
  channelFactory?: SyncChannelFactory;
  syncChannelFactory?: SyncChannelFactory;
  mountPresentShell?: (options: ShellOptions) => Promise<PresentShell>;
  window?: Window;
  document?: Document;
  bus?: EventTarget;
  console?: Pick<Console, "error">;
  now?: () => number;
  reload?: () => void;
};

export type RemoteControlsOptions = {
  root: HTMLElement;
  document?: Document;
  bus?: EventTarget;
};

export type RemoteSyncBridgeOptions = {
  slides: ReadonlyArray<RemoteSlide>;
  channelFactory?: SyncChannelFactory;
  bus?: EventTarget;
  now?: () => number;
  getCurrentPosition(): RemotePosition | null;
  setCurrentPosition(position: RemotePosition): void;
  getTimerState(): RemoteTimerAnchor | null;
  setTimerState(state: RemoteTimerAnchor): void;
  setSynced(): void;
  setEnded(): void;
  onSessionChange(): void;
  console?: Pick<Console, "error">;
};

export type RemotePointerBridgeOptions = {
  previewRoot: HTMLElement;
  bus?: EventTarget;
  fetcher?: typeof fetch;
  window?: Window;
  now?: () => number;
  console?: Pick<Console, "error">;
};

export async function mountRemoteView(options: RemoteViewOptions): Promise<RemoteView> {
  const view = new RemoteController(options);
  await view.load();
  return view;
}

export function installRemoteControls(options: RemoteControlsOptions): () => void {
  const doc = options.document ?? document;
  const bus = options.bus ?? window;
  const root = options.root;
  root.classList.remove("peitho-remote-error");
  root.replaceChildren();

  const container = doc.createElement("section");
  container.className = "peitho-remote";
  container.dataset.peithoEnded = "false";

  const preview = createDimmableRow(doc, "div", "peitho-remote-preview");
  preview.dataset.peithoRemote = "preview";

  const titlebar = createDimmableRow(doc, "div", "peitho-remote-titlebar");
  const title = doc.createElement("div");
  title.className = "peitho-remote-title";
  title.dataset.peithoRemote = "title";
  title.textContent = "Loading";
  const counter = doc.createElement("div");
  counter.className = "peitho-remote-counter";
  counter.dataset.peithoRemote = "counter";
  counter.textContent = "– / –";
  titlebar.append(title, counter);

  const chase = createDimmableRow(doc, "div", "peitho-remote-chase");
  chase.dataset.peithoRemote = "chase";
  chase.dataset.peithoChase = "slide";
  const chaseTrack = doc.createElement("div");
  chaseTrack.className = "peitho-remote-chase-track";
  chaseTrack.dataset.peithoRemote = "chase-track";
  const chaseFill = doc.createElement("div");
  chaseFill.className = "peitho-remote-chase-fill";
  chaseFill.dataset.peithoRemote = "chase-fill";
  chaseTrack.append(chaseFill);
  const rabbit = doc.createElement("span");
  rabbit.className = "peitho-remote-chase-marker";
  rabbit.dataset.peithoRemote = "marker-rabbit";
  rabbit.setAttribute("aria-label", "slide progress");
  rabbit.textContent = "🐰";
  const turtle = doc.createElement("span");
  turtle.className = "peitho-remote-chase-marker";
  turtle.dataset.peithoRemote = "marker-turtle";
  turtle.setAttribute("aria-label", "time progress");
  turtle.textContent = "🐢";
  chase.append(chaseTrack, rabbit, turtle);

  const pace = createDimmableRow(doc, "div", "peitho-remote-pace");
  const timerButton = doc.createElement("button");
  timerButton.type = "button";
  timerButton.className = "peitho-remote-timer-button";
  timerButton.dataset.peithoAction = "timer";
  timerButton.dataset.peithoRunning = "false";
  timerButton.dataset.peithoTimerAction = "start";
  timerButton.disabled = true;
  timerButton.setAttribute("aria-label", "Start timer");
  const timerIcon = doc.createElement("span");
  timerIcon.className = "peitho-remote-timer-icon";
  timerIcon.dataset.peithoIcon = "play";
  timerButton.append(timerIcon);
  const resetButton = doc.createElement("button");
  resetButton.type = "button";
  resetButton.className = "peitho-remote-reset-button";
  resetButton.dataset.peithoAction = "timer-reset";
  resetButton.disabled = true;
  resetButton.setAttribute("aria-label", "Reset timer");
  resetButton.textContent = "↺";
  const elapsedRow = doc.createElement("div");
  elapsedRow.className = "peitho-remote-elapsed-row";
  elapsedRow.dataset.peithoRemote = "elapsed-row";
  const elapsed = doc.createElement("span");
  elapsed.className = "peitho-remote-elapsed";
  elapsed.dataset.peithoRemote = "elapsed";
  elapsed.textContent = "0:00";
  const separator = doc.createElement("span");
  separator.className = "peitho-remote-time-separator";
  separator.dataset.peithoRemote = "time-separator";
  separator.textContent = "/";
  separator.hidden = true;
  const planned = doc.createElement("span");
  planned.className = "peitho-remote-planned";
  planned.dataset.peithoRemote = "planned";
  planned.hidden = true;
  elapsedRow.append(elapsed, separator, planned);
  const delta = doc.createElement("span");
  delta.className = "peitho-remote-pace-delta";
  delta.dataset.peithoRemote = "pace-delta";
  delta.hidden = true;
  pace.append(timerButton, resetButton, elapsedRow, delta);

  const notesPanel = createDimmableRow(doc, "section", "peitho-remote-notes");
  const notesCaption = doc.createElement("div");
  notesCaption.className = "peitho-remote-notes-caption";
  notesCaption.textContent = "NOTES";
  const notesBody = doc.createElement("div");
  notesBody.className = "peitho-remote-notes-body";
  notesBody.dataset.peithoRemote = "notes";
  notesPanel.append(notesCaption, notesBody);

  const pointerMode = createDimmableRow(doc, "div", "peitho-remote-pointer-mode");
  pointerMode.dataset.peithoRemote = "pointer-mode";
  pointerMode.setAttribute("role", "group");
  pointerMode.setAttribute("aria-label", "Pointer mode");
  const pointerOff = remotePointerModeButton(doc, "off", "Off");
  const pointerOn = remotePointerModeButton(doc, "pointer", "Pointer");
  pointerMode.append(pointerOff, pointerOn);

  const actions = doc.createElement("div");
  actions.className = "peitho-remote-actions";
  const prev = remoteButton(doc, "prev", "Previous");
  const next = remoteButton(doc, "next", "Next");
  actions.append(prev, next);

  let currentPointerMode: PointerMode = "off";
  const setPointerMode = (mode: PointerMode): void => {
    if (mode === currentPointerMode) return;
    currentPointerMode = mode;
    pointerOff.setAttribute("aria-pressed", mode === "off" ? "true" : "false");
    pointerOn.setAttribute("aria-pressed", mode === "pointer" ? "true" : "false");
    dispatchPointerModeChange(bus, mode);
  };
  const onPrev = (): void => dispatchNavigate(bus, "prev");
  const onNext = (): void => dispatchNavigate(bus, "next");
  const onPointerOff = (): void => setPointerMode("off");
  const onPointerOn = (): void => setPointerMode("pointer");
  const onTimer = (): void => {
    const action = timerButton.dataset.peithoTimerAction;
    if (action === "start" || action === "pause" || action === "resume") {
      dispatchTimerControl(bus, action);
    }
  };
  const onReset = (): void => dispatchTimerControl(bus, "reset");
  let scrubPointerId: number | null = null;
  const scrubRatio = (event: PointerEvent): number => {
    const rect = chase.getBoundingClientRect();
    if (!(rect.width > 0)) return 0;
    return clamp01((event.clientX - rect.left) / rect.width);
  };
  const onScrubDown = (event: PointerEvent): void => {
    if (scrubPointerId !== null || hasChordModifier(event) || event.button !== 0) return;
    scrubPointerId = event.pointerId;
    if (typeof chase.setPointerCapture === "function") {
      try {
        chase.setPointerCapture(event.pointerId);
      } catch {
        // A pointer that is already gone cannot be captured; move/up still arrive.
      }
    }
    event.preventDefault();
    dispatchScrub(bus, { phase: "move", ratio: scrubRatio(event) });
  };
  const onScrubMove = (event: PointerEvent): void => {
    if (scrubPointerId !== event.pointerId) return;
    dispatchScrub(bus, { phase: "move", ratio: scrubRatio(event) });
  };
  const onScrubUp = (event: PointerEvent): void => {
    if (scrubPointerId !== event.pointerId) return;
    scrubPointerId = null;
    dispatchScrub(bus, { phase: "commit", ratio: scrubRatio(event) });
  };
  const onScrubCancel = (event: PointerEvent): void => {
    if (scrubPointerId !== event.pointerId) return;
    scrubPointerId = null;
    dispatchScrub(bus, { phase: "cancel" });
  };
  prev.addEventListener("click", onPrev);
  next.addEventListener("click", onNext);
  pointerOff.addEventListener("click", onPointerOff);
  pointerOn.addEventListener("click", onPointerOn);
  timerButton.addEventListener("click", onTimer);
  resetButton.addEventListener("click", onReset);
  chase.addEventListener("pointerdown", onScrubDown);
  chase.addEventListener("pointermove", onScrubMove);
  chase.addEventListener("pointerup", onScrubUp);
  chase.addEventListener("pointercancel", onScrubCancel);

  /**
   * This is the remote's vertical composition contract. Adding a row here is a
   * design change: decide whether it dims on Ended, and whether it reserves
   * vertical space even when it has no content.
   */
  const rows: RemoteRow[] = [
    { kind: "dimmable", element: preview },
    { kind: "dimmable", element: titlebar },
    { kind: "dimmable", element: chase },
    { kind: "dimmable", element: pace },
    { kind: "dimmable", element: notesPanel },
    { kind: "dimmable", element: pointerMode },
    { kind: "actions", element: actions }
  ];
  container.append(...rows.map((row) => row.element));
  root.append(container);

  return () => {
    prev.removeEventListener("click", onPrev);
    next.removeEventListener("click", onNext);
    pointerOff.removeEventListener("click", onPointerOff);
    pointerOn.removeEventListener("click", onPointerOn);
    timerButton.removeEventListener("click", onTimer);
    resetButton.removeEventListener("click", onReset);
    chase.removeEventListener("pointerdown", onScrubDown);
    chase.removeEventListener("pointermove", onScrubMove);
    chase.removeEventListener("pointerup", onScrubUp);
    chase.removeEventListener("pointercancel", onScrubCancel);
    container.remove();
  };
}

export function createDimmableRow(
  doc: Document,
  tag: string,
  ...classNames: string[]
): RemoteRowElement {
  const el = doc.createElement(tag);
  el.classList.add("peitho-remote-dim-on-end", ...classNames);
  return el as RemoteRowElement;
}

function remotePointerModeButton(
  doc: Document,
  mode: PointerMode,
  label: string
): HTMLButtonElement {
  const button = doc.createElement("button");
  button.type = "button";
  button.dataset.peithoPointerMode = mode;
  button.setAttribute("aria-pressed", mode === "off" ? "true" : "false");
  button.textContent = label;
  return button;
}

export function installRemotePointerBridge(options: RemotePointerBridgeOptions): () => void {
  const win = options.window ?? window;
  const bus = options.bus ?? win;
  const fetcher = options.fetcher ?? fetch.bind(globalThis);
  const log = options.console ?? console;
  const now = options.now ?? Date.now;
  const previewRoot = options.previewRoot;
  let mode: PointerMode = "off";
  let activePointerId: number | null = null;
  let listenersInstalled = false;
  let pendingMove: PointerMoveDetail | null = null;
  let frame: number | null = null;
  let previousTouchAction: string | null = null;

  const requestFrame = (callback: FrameRequestCallback): number => {
    if (typeof win.requestAnimationFrame === "function") {
      return win.requestAnimationFrame(callback);
    }
    return win.setTimeout(() => callback(now()), 16);
  };
  const cancelFrame = (handle: number): void => {
    if (typeof win.cancelAnimationFrame === "function") {
      win.cancelAnimationFrame(handle);
      return;
    }
    win.clearTimeout(handle);
  };

  const postPointer = (message: { move: PointerMoveDetail } | { up: true }): void => {
    let request: Promise<Response>;
    try {
      request = fetcher("/pointer", {
        method: "POST",
        body: JSON.stringify(message),
        keepalive: true,
        headers: { "Content-Type": "application/json" }
      });
    } catch (error: unknown) {
      log.error(`Failed to post pointer message: ${String(error)}`);
      return;
    }
    void request
      .then((response) => {
        if (!response.ok) {
          log.error(`Failed to post pointer message: ${response.status}`);
        }
      })
      .catch((error: unknown) => {
        log.error(`Failed to post pointer message: ${String(error)}`);
      });
  };

  const cancelPendingMove = (): void => {
    pendingMove = null;
    if (frame === null) return;
    cancelFrame(frame);
    frame = null;
  };

  const flushMove = (): void => {
    frame = null;
    const move = pendingMove;
    pendingMove = null;
    if (mode !== "pointer" || move == null) return;
    postPointer({ move });
  };

  const queueMove = (move: PointerMoveDetail): void => {
    pendingMove = move;
    if (frame !== null) return;
    frame = requestFrame(flushMove);
  };

  const pointForEvent = (event: PointerEvent): PointerMoveDetail | null => {
    const rect = previewRoot.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    return {
      x: clamp01((event.clientX - rect.left) / rect.width),
      y: clamp01((event.clientY - rect.top) / rect.height)
    };
  };

  const onPointerDown = (event: PointerEvent): void => {
    if (mode !== "pointer" || hasChordModifier(event) || event.button !== 0) return;
    const point = pointForEvent(event);
    if (point == null) return;
    activePointerId = event.pointerId;
    event.preventDefault();
    dispatchPointerMove(bus, point);
  };

  const onPointerMove = (event: PointerEvent): void => {
    if (mode !== "pointer" || activePointerId !== event.pointerId || hasChordModifier(event)) {
      return;
    }
    const point = pointForEvent(event);
    if (point == null) return;
    event.preventDefault();
    dispatchPointerMove(bus, point);
  };

  const onPointerEnd = (event: PointerEvent): void => {
    if (mode !== "pointer" || activePointerId !== event.pointerId) return;
    activePointerId = null;
    event.preventDefault();
    dispatchPointerUp(bus);
  };

  const installPointerListeners = (): void => {
    if (listenersInstalled) return;
    listenersInstalled = true;
    previousTouchAction = previewRoot.style.touchAction;
    previewRoot.style.touchAction = "none";
    previewRoot.dataset.peithoPointerMode = "pointer";
    previewRoot.addEventListener("pointerdown", onPointerDown);
    previewRoot.addEventListener("pointermove", onPointerMove);
    previewRoot.addEventListener("pointerup", onPointerEnd);
    previewRoot.addEventListener("pointercancel", onPointerEnd);
    previewRoot.addEventListener("pointerleave", onPointerEnd);
  };

  const removePointerListeners = (sendFinalUp: boolean): void => {
    if (listenersInstalled) {
      previewRoot.removeEventListener("pointerdown", onPointerDown);
      previewRoot.removeEventListener("pointermove", onPointerMove);
      previewRoot.removeEventListener("pointerup", onPointerEnd);
      previewRoot.removeEventListener("pointercancel", onPointerEnd);
      previewRoot.removeEventListener("pointerleave", onPointerEnd);
      listenersInstalled = false;
    }
    activePointerId = null;
    cancelPendingMove();
    if (previousTouchAction !== null) {
      previewRoot.style.touchAction = previousTouchAction;
      previousTouchAction = null;
    }
    delete previewRoot.dataset.peithoPointerMode;
    if (sendFinalUp) postPointer({ up: true });
  };

  const onModeChange = (event: Event): void => {
    const next = (event as CustomEvent<PointerModeChangeDetail>).detail?.mode;
    if (next !== "off" && next !== "pointer") {
      log.error("Invalid peitho:pointermodechange event");
      return;
    }
    if (next === mode) return;
    mode = next;
    if (mode === "pointer") {
      installPointerListeners();
    } else {
      removePointerListeners(true);
    }
  };

  const onPointerMoveRequest = (event: Event): void => {
    if (mode !== "pointer") return;
    const detail = (event as CustomEvent<PointerMoveDetail>).detail;
    if (!isPointerMoveDetail(detail)) {
      log.error("Invalid peitho:pointermove event");
      return;
    }
    queueMove(detail);
  };

  const onPointerUpRequest = (): void => {
    if (mode !== "pointer") return;
    activePointerId = null;
    cancelPendingMove();
    postPointer({ up: true });
  };

  bus.addEventListener("peitho:pointermodechange", onModeChange);
  bus.addEventListener("peitho:pointermove", onPointerMoveRequest);
  bus.addEventListener("peitho:pointerup", onPointerUpRequest);

  return () => {
    bus.removeEventListener("peitho:pointermodechange", onModeChange);
    bus.removeEventListener("peitho:pointermove", onPointerMoveRequest);
    bus.removeEventListener("peitho:pointerup", onPointerUpRequest);
    removePointerListeners(mode === "pointer");
    mode = "off";
  };
}

export function installRemoteSyncBridge(options: RemoteSyncBridgeOptions): () => void {
  const bus = options.bus ?? window;
  const log = options.console ?? console;
  const now = options.now ?? Date.now;
  const channel = (options.channelFactory ?? serverSyncChannelFactory())("peitho-sync");
  let synced = false;

  const onNavigate = (event: Event): void => {
    if (!synced) return;
    const to = (event as CustomEvent<{ to?: unknown }>).detail?.to;
    const target =
      to === "next" || to === "prev"
        ? resolveRemoteTarget(options.slides, options.getCurrentPosition(), to)
        : isRemotePosition(to)
          ? clampRemotePosition(to, options.slides)
          : null;
    if (target === null) return;
    channel.postMessage(target);
    options.setCurrentPosition(target);
  };

  const onTimerControl = (event: Event): void => {
    if (!synced) return;
    const action = (event as CustomEvent<TimerControlDetail>).detail?.action;
    if (action !== "start" && action !== "pause" && action !== "resume" && action !== "reset") {
      log.error("Invalid peitho:timercontrol event");
      return;
    }
    const next = nextTimerStateForAction(action, options.getTimerState(), now());
    if (next === null) return;
    channel.postMessage({
      timer: { running: next.running, elapsedMs: Math.round(next.elapsedMs) }
    });
    options.setTimerState(next);
  };

  channel.onmessage = (event: { data: unknown }): void => {
    const data = event.data;
    if (isSyncedSyncMessage(data)) {
      synced = true;
      options.setSynced();
      return;
    }
    if (isCloseSyncMessage(data)) {
      options.setEnded();
      return;
    }
    if (isIndexSyncMessage(data)) {
      options.setCurrentPosition({ index: data.index, step: data.step });
      return;
    }
    if (isTimerReplaySyncMessage(data)) {
      const serverAdvance = data.timer.running ? Math.max(0, data.nowMs - data.timer.atMs) : 0;
      options.setTimerState({
        running: data.timer.running,
        elapsedMs: data.timer.elapsedMs + serverAdvance,
        receivedAtMs: now()
      });
      return;
    }
    if (isSessionChangedSyncMessage(data)) {
      options.onSessionChange();
      return;
    }
    if (
      isSwappedSyncMessage(data) ||
      isPreviewViewSyncMessage(data) ||
      isBuildErrorSyncMessage(data) ||
      isTimerSyncMessage(data)
    ) {
      return;
    }
    log.error("Invalid peitho remote sync message");
  };

  bus.addEventListener("peitho:navigate", onNavigate);
  bus.addEventListener("peitho:timercontrol", onTimerControl);
  return () => {
    bus.removeEventListener("peitho:navigate", onNavigate);
    bus.removeEventListener("peitho:timercontrol", onTimerControl);
    channel.onmessage = null;
    channel.close();
  };
}

class RemoteController implements RemoteView {
  manifest: Manifest | null = null;
  private readonly root: HTMLElement;
  private readonly manifestUrl: string;
  private readonly notesUrl: string;
  private readonly fetcher: typeof fetch;
  private readonly channelFactory?: SyncChannelFactory;
  private readonly mountPresentShell: (options: ShellOptions) => Promise<PresentShell>;
  private readonly win: Window;
  private readonly doc: Document;
  private readonly bus: EventTarget;
  private readonly previewBus = new EventTarget();
  private readonly log: Pick<Console, "error">;
  private readonly now: () => number;
  private readonly reload: () => void;
  private state: RemoteViewState = { kind: "loading" };
  private notes: Notes = { version: 1, notes: {} };
  private renderedNotesValue: string | null = null;
  private slides: RemoteSlide[] = [];
  private currentPosition: RemotePosition | null = null;
  /** Candidate shown only on this remote while a finger is on the chase bar. */
  private scrubPosition: RemotePosition | null = null;
  private timerState: RemoteTimerAnchor | null = null;
  private controlsCleanup: (() => void) | null = null;
  private syncCleanup: (() => void) | null = null;
  private pointerCleanup: (() => void) | null = null;
  private previewShell: PresentShell | null = null;
  private destroyed = false;
  private timerInterval: number | null = null;

  constructor(options: RemoteViewOptions) {
    this.root = options.root;
    this.manifestUrl = options.manifestUrl ?? "manifest.json";
    this.notesUrl = options.notesUrl ?? "notes.json";
    this.fetcher = options.fetcher ?? fetch.bind(globalThis);
    this.channelFactory = options.syncChannelFactory ?? options.channelFactory;
    this.mountPresentShell = options.mountPresentShell ?? defaultMountPresentShell;
    this.win = options.window ?? window;
    this.doc = options.document ?? document;
    this.bus = options.bus ?? this.win;
    this.log = options.console ?? console;
    this.now = options.now ?? Date.now;
    this.reload = options.reload ?? (() => this.win.location.reload());
  }

  get currentIndex(): number | null {
    return this.currentPosition?.index ?? null;
  }

  private get displayedPosition(): RemotePosition | null {
    return this.scrubPosition ?? this.currentPosition;
  }

  private readonly onScrub = (event: Event): void => {
    const detail = (event as CustomEvent<unknown>).detail;
    if (!isScrubDetail(detail)) {
      this.log.error("Invalid peitho:scrub event");
      return;
    }
    if (detail.phase === "cancel" || !canInteract(this.state)) {
      this.setScrubPosition(null);
      return;
    }
    const index = indexAtProgress(this.slides, detail.ratio);
    if (index === null) {
      this.setScrubPosition(null);
      return;
    }
    if (detail.phase === "move") {
      this.setScrubPosition({ index, step: 0 });
      return;
    }
    this.setScrubPosition(null);
    // Releasing on the current slide keeps its reveal step.
    if (index === this.currentPosition?.index) return;
    this.bus.dispatchEvent(
      new CustomEvent("peitho:navigate", { detail: { to: { index, step: 0 } } })
    );
  };

  private setScrubPosition(position: RemotePosition | null): void {
    const previous = this.scrubPosition;
    if (previous?.index === position?.index && previous?.step === position?.step) return;
    this.scrubPosition = position;
    this.render();
  }

  async load(): Promise<void> {
    try {
      const manifest = await this.fetchJson<Manifest>(this.manifestUrl);
      this.manifest = manifest;
      this.notes = await this.fetchNotes();
      this.slides = manifest.slides.map((slide) => ({
        key: slide.key,
        skip: slide.skip === true,
        title: slide.text.title,
        revealSteps: revealStepCount(slide)
      }));
      this.currentPosition = initialRemotePosition(this.slides);
      this.controlsCleanup = installRemoteControls({
        root: this.root,
        document: this.doc,
        bus: this.bus
      });
      this.bus.addEventListener("peitho:scrub", this.onScrub);
      const previewRoot = this.root.querySelector<HTMLElement>('[data-peitho-remote="preview"]');
      if (previewRoot != null) {
        this.pointerCleanup = installRemotePointerBridge({
          bus: this.bus,
          previewRoot,
          fetcher: this.fetcher,
          window: this.win,
          now: this.now,
          console: this.log
        });
      }
      this.render();
      this.syncCleanup = installRemoteSyncBridge({
        slides: this.slides,
        channelFactory: this.channelFactory,
        bus: this.bus,
        now: this.now,
        getCurrentPosition: () => this.currentPosition,
        setCurrentPosition: (position) => this.setCurrentPosition(position),
        getTimerState: () => this.timerState,
        setTimerState: (state) => this.setTimerState(state),
        setSynced: () => this.setSynced(),
        setEnded: () => this.setEnded(),
        onSessionChange: () => this.reload(),
        console: this.log
      });
      if (previewRoot != null) void this.mountPreview(previewRoot, manifest);
    } catch (error) {
      this.showError(error instanceof Error ? error.message : String(error));
    }
  }

  destroy(): void {
    this.destroyed = true;
    this.bus.removeEventListener("peitho:scrub", this.onScrub);
    this.clearTimerInterval();
    this.pointerCleanup?.();
    this.pointerCleanup = null;
    this.syncCleanup?.();
    this.syncCleanup = null;
    this.previewShell?.destroy();
    this.previewShell = null;
    this.controlsCleanup?.();
    this.controlsCleanup = null;
  }

  private async mountPreview(previewRoot: HTMLElement, manifest: Manifest): Promise<void> {
    try {
      const shell = await this.mountPresentShell({
        root: previewRoot,
        fetcher: this.fetcher,
        window: this.win,
        document: this.doc,
        bus: this.previewBus,
        manifest,
        now: this.now,
        inertSlides: true,
        viewport: paneViewport(previewRoot)
      });
      if (this.destroyed) {
        shell.destroy();
        return;
      }
      this.previewShell = shell;
      // Replay the latest position after the mirror finishes loading.
      this.syncPreview(this.displayedPosition);
    } catch (error) {
      const message = `Failed to load preview: ${error instanceof Error ? error.message : String(error)}`;
      this.log.error(message);
    }
  }

  private async fetchJson<T>(url: string): Promise<T> {
    const response = await this.fetcher(url);
    if (!response.ok) throw new Error(`Failed to load ${url}: ${response.status}`);
    return response.json() as Promise<T>;
  }

  private async fetchNotes(): Promise<Notes> {
    try {
      return await this.fetchJson<Notes>(this.notesUrl);
    } catch (error) {
      this.log.error(
        `Failed to load ${this.notesUrl}: ${error instanceof Error ? error.message : String(error)}`
      );
      return { version: 1, notes: {} };
    }
  }

  private setCurrentPosition(position: RemotePosition): void {
    this.currentPosition = clampRemotePosition(position, this.slides);
    this.render();
  }

  private setTimerState(state: RemoteTimerAnchor): void {
    this.timerState = {
      running: state.running,
      elapsedMs: Math.max(0, state.elapsedMs),
      receivedAtMs: state.receivedAtMs
    };
    this.render();
  }

  private setSynced(): void {
    if (this.state.kind !== "loading") return;
    this.state = { kind: "active", synced: true };
    this.render();
  }

  private setEnded(): void {
    this.state = { kind: "ended" };
    this.scrubPosition = null;
    this.clearTimerInterval();
    this.render();
  }

  private render(): void {
    const manifest = this.manifest;
    if (manifest == null) return;
    const container = this.root.querySelector<HTMLElement>(".peitho-remote");
    if (container == null) return;
    container.dataset.peithoEnded = isReadOnly(this.state) ? "true" : "false";
    container.dataset.peithoScrubbing = this.scrubPosition == null ? "false" : "true";
    const currentPosition = this.currentPosition;
    const currentIndex = currentPosition?.index ?? null;
    const slide = currentIndex == null ? null : manifest.slides[currentIndex];
    const displayedPosition = this.displayedPosition;
    const displayedIndex = displayedPosition?.index ?? null;
    const displayedSlide = displayedIndex == null ? null : manifest.slides[displayedIndex];
    const total = this.slides.length;

    setText(this.root, "title", slideTitle(displayedSlide?.text.title));
    setText(
      this.root,
      "counter",
      displayedIndex == null ? `– / ${total}` : `${displayedIndex + 1} / ${total}`
    );

    this.renderChase(manifest, displayedIndex);
    this.renderPaceStatic(manifest);
    this.renderTimeDependentChrome(manifest, currentIndex);
    this.renderSection(manifest, currentIndex);
    this.renderNotes(slide?.key);
    this.renderButtons(currentPosition);
    this.syncPreview(displayedPosition);
    this.updateTimerInterval();
  }

  private renderChase(manifest: Manifest, currentIndex: number | null): void {
    const rabbit = this.root.querySelector<HTMLElement>('[data-peitho-remote="marker-rabbit"]');
    if (rabbit == null) return;
    const plannedDurationMs = validPlannedDurationMs(manifest);
    const planned = plannedDurationMs != null;
    rabbit.hidden = !planned;
    if (planned) setChaseMarker(rabbit, slideFraction(manifest, currentIndex));
  }

  private renderPaceStatic(manifest: Manifest): void {
    const elapsedRow = this.root.querySelector<HTMLElement>('[data-peitho-remote="elapsed-row"]');
    if (elapsedRow == null) return;
    const separator = elapsedRow.querySelector<HTMLElement>('[data-peitho-remote="time-separator"]');
    const planned = elapsedRow.querySelector<HTMLElement>('[data-peitho-remote="planned"]');
    const plannedDurationMs = validPlannedDurationMs(manifest);
    if (separator != null) separator.hidden = plannedDurationMs == null;
    if (planned != null) {
      planned.hidden = plannedDurationMs == null;
      planned.textContent = plannedDurationMs == null ? "" : formatMinuteSeconds(plannedDurationMs);
    }
  }

  private renderTimeDependentChrome(manifest: Manifest, currentIndex: number | null): void {
    const timerButton = this.root.querySelector<HTMLButtonElement>('[data-peitho-action="timer"]');
    const resetButton = this.root.querySelector<HTMLButtonElement>(
      '[data-peitho-action="timer-reset"]'
    );
    const elapsed = this.root.querySelector<HTMLElement>('[data-peitho-remote="elapsed"]');
    if (timerButton == null || resetButton == null || elapsed == null) return;

    const elapsedMs = this.currentElapsedMs();
    const state = timerVisualState(this.timerState, elapsedMs);
    timerButton.disabled = !canInteract(this.state);
    resetButton.disabled = !canInteract(this.state) || state === "stopped";
    timerButton.dataset.peithoRunning = state === "running" ? "true" : "false";
    timerButton.dataset.peithoTimerAction = playpauseActionFor(state);
    timerButton.setAttribute("aria-label", timerAriaLabel(state));
    const icon = timerButton.querySelector<HTMLElement>(".peitho-remote-timer-icon");
    if (icon != null) icon.dataset.peithoIcon = state === "running" ? "pause" : "play";

    elapsed.textContent = formatMinuteSeconds(elapsedMs);

    this.updateChaseTime(manifest, currentIndex, elapsedMs, state);
  }

  private updateChaseTime(
    manifest: Manifest,
    currentIndex: number | null,
    elapsedMs: number,
    state: TimerVisualState
  ): void {
    const chase = this.root.querySelector<HTMLElement>('[data-peitho-remote="chase"]');
    const fill = this.root.querySelector<HTMLElement>('[data-peitho-remote="chase-fill"]');
    const rabbit = this.root.querySelector<HTMLElement>('[data-peitho-remote="marker-rabbit"]');
    const turtle = this.root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]');
    const delta = this.root.querySelector<HTMLElement>('[data-peitho-remote="pace-delta"]');
    if (chase == null || fill == null || rabbit == null || turtle == null || delta == null) return;

    const plannedDurationMs = validPlannedDurationMs(manifest);
    if (plannedDurationMs == null) {
      chase.dataset.peithoChase = "slide";
      chase.classList.remove("peitho-remote-chase-overrun");
      rabbit.hidden = true;
      turtle.hidden = true;
      delta.hidden = true;
      delta.textContent = "";
      delete delta.dataset.peithoPace;
      setChaseFill(fill, slideFraction(manifest, this.displayedPosition?.index ?? null));
      return;
    }

    chase.dataset.peithoChase = "time";
    rabbit.hidden = false;
    turtle.hidden = false;
    const overrun = isOverrun(elapsedMs, plannedDurationMs);
    chase.classList.toggle("peitho-remote-chase-overrun", overrun);
    const turtleFraction = clamp01(elapsedMs / plannedDurationMs);
    setChaseMarker(turtle, turtleFraction);
    setChaseFill(fill, turtleFraction);

    if (currentIndex == null) {
      delta.hidden = true;
      delta.textContent = "";
      delete delta.dataset.peithoPace;
      return;
    }
    const paceState = remotePaceState(manifest, currentIndex, elapsedMs, state === "running");
    if (paceState == null) {
      delta.hidden = true;
      delta.textContent = "";
      delete delta.dataset.peithoPace;
      return;
    }
    delta.hidden = false;
    delta.dataset.peithoPace = paceState.kind;
    delta.textContent = paceState.label;
  }

  private renderSection(manifest: Manifest, currentIndex: number | null): void {
    const existing = this.root.querySelector<HTMLElement>('[data-peitho-remote="section"]');
    if (currentIndex == null || manifest.sections.length === 0) {
      existing?.remove();
      return;
    }
    const sectionIndex = sectionIndexForSlide(manifest.sections, currentIndex);
    if (sectionIndex < 0) {
      existing?.remove();
      return;
    }
    const section = manifest.sections[sectionIndex];
    const sectionSlideCount = section.endIndex - section.startIndex + 1;
    const sectionOffset = currentIndex - section.startIndex + 1;
    const sectionLine = existing ?? createDimmableRow(this.doc, "div", "peitho-remote-section");
    sectionLine.dataset.peithoRemote = "section";
    const name = this.doc.createElement("b");
    name.textContent = section.name;
    sectionLine.replaceChildren(
      name,
      this.doc.createTextNode(` · slide ${sectionOffset} / ${sectionSlideCount} in section`)
    );
    if (existing == null) {
      const notes = this.root.querySelector<HTMLElement>(".peitho-remote-notes");
      notes?.before(sectionLine);
    }
  }

  private renderNotes(slideKey: string | undefined): void {
    const notes = this.root.querySelector<HTMLElement>('[data-peitho-remote="notes"]');
    if (notes == null) return;
    const value = slideKey == null ? null : this.notes.notes[slideKey];
    if (value == null || value.length === 0) {
      this.setNotesText(notes, "No notes for this slide");
      notes.dataset.peithoEmpty = "true";
      return;
    }
    this.setNotesText(notes, value);
    notes.dataset.peithoEmpty = "false";
  }

  private setNotesText(notes: HTMLElement, value: string): void {
    if (this.renderedNotesValue === value) return;
    notes.textContent = value;
    this.renderedNotesValue = value;
  }

  private renderButtons(currentPosition: RemotePosition | null): void {
    const prev = this.root.querySelector<HTMLButtonElement>('[data-peitho-action="prev"]');
    const next = this.root.querySelector<HTMLButtonElement>('[data-peitho-action="next"]');
    if (prev == null || next == null) return;
    prev.disabled =
      !canInteract(this.state) ||
      resolveRemoteTarget(this.slides, currentPosition, "prev") === null;
    next.disabled =
      !canInteract(this.state) ||
      resolveRemoteTarget(this.slides, currentPosition, "next") === null;
  }

  private syncPreview(position: RemotePosition | null): void {
    if (this.previewShell?.manifest == null || position == null) return;
    this.previewBus.dispatchEvent(
      new CustomEvent("peitho:navigate", {
        detail: { to: { index: position.index, step: position.step } }
      })
    );
  }

  private currentElapsedMs(): number {
    return currentTimerElapsedMs(this.timerState, this.now());
  }

  private updateTimerInterval(): void {
    if (isReadOnly(this.state) || this.timerState?.running !== true) {
      this.clearTimerInterval();
      return;
    }
    if (this.timerInterval != null) return;
    this.timerInterval = this.win.setInterval(() => {
      const manifest = this.manifest;
      if (manifest == null) return;
      this.renderTimeDependentChrome(manifest, this.currentIndex);
    }, 1000);
  }

  private clearTimerInterval(): void {
    if (this.timerInterval == null) return;
    this.win.clearInterval(this.timerInterval);
    this.timerInterval = null;
  }

  private showError(message: string): void {
    this.destroy();
    this.root.replaceChildren();
    this.root.className = "peitho-remote-error";
    this.root.textContent = message;
  }
}

function remoteButton(doc: Document, action: "prev" | "next", label: string): HTMLButtonElement {
  const button = doc.createElement("button");
  button.type = "button";
  button.disabled = true;
  button.dataset.peithoAction = action;
  button.dataset.peithoDirection = action;
  const arrow = doc.createElement("span");
  arrow.className = "peitho-remote-action-arrow";
  arrow.setAttribute("aria-hidden", "true");
  arrow.textContent = action === "prev" ? "‹" : "›";
  const labelSpan = doc.createElement("span");
  labelSpan.className = "peitho-remote-action-label";
  labelSpan.textContent = label;
  if (action === "prev") {
    button.append(arrow, labelSpan);
  } else {
    button.append(labelSpan, arrow);
  }
  return button;
}

function dispatchScrub(bus: EventTarget, detail: ScrubDetail): void {
  bus.dispatchEvent(new CustomEvent<ScrubDetail>("peitho:scrub", { detail }));
}

function isScrubDetail(value: unknown): value is ScrubDetail {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as { phase?: unknown; ratio?: unknown };
  if (candidate.phase === "cancel") return true;
  return (
    (candidate.phase === "move" || candidate.phase === "commit") &&
    isUnitCoordinate(candidate.ratio)
  );
}

function isRemotePosition(value: unknown): value is RemotePosition {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Partial<RemotePosition>;
  return (
    Number.isInteger(candidate.index) &&
    (candidate.index as number) >= 0 &&
    Number.isInteger(candidate.step) &&
    (candidate.step as number) >= 0
  );
}

function dispatchNavigate(bus: EventTarget, to: "prev" | "next"): void {
  bus.dispatchEvent(new CustomEvent("peitho:navigate", { detail: { to } }));
}

function dispatchTimerControl(bus: EventTarget, action: TimerControlDetail["action"]): void {
  bus.dispatchEvent(new CustomEvent<TimerControlDetail>("peitho:timercontrol", { detail: { action } }));
}

function dispatchPointerModeChange(bus: EventTarget, mode: PointerMode): void {
  bus.dispatchEvent(
    new CustomEvent<PointerModeChangeDetail>("peitho:pointermodechange", { detail: { mode } })
  );
}

function dispatchPointerMove(bus: EventTarget, detail: PointerMoveDetail): void {
  bus.dispatchEvent(new CustomEvent<PointerMoveDetail>("peitho:pointermove", { detail }));
}

function dispatchPointerUp(bus: EventTarget): void {
  bus.dispatchEvent(new CustomEvent("peitho:pointerup"));
}

function isPointerMoveDetail(value: unknown): value is PointerMoveDetail {
  if (typeof value !== "object" || value === null) return false;
  const candidate = value as Partial<PointerMoveDetail>;
  return isUnitCoordinate(candidate.x) && isUnitCoordinate(candidate.y);
}

function isUnitCoordinate(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value) && value >= 0 && value <= 1;
}

function resolveRemoteTarget(
  slides: ReadonlyArray<RemoteSlide>,
  currentPosition: RemotePosition | null,
  to: "prev" | "next"
): RemotePosition | null {
  const current = clampRemotePosition(currentPosition ?? initialRemotePosition(slides), slides);
  if (current === null) return null;
  return resolveStepTarget(slides, current, to === "next" ? 1 : -1);
}

function initialRemotePosition(slides: ReadonlyArray<RemoteSlide>): RemotePosition | null {
  const index = initialSlideIndex(slides);
  return index === null ? null : { index, step: 0 };
}

function clampRemotePosition(
  position: RemotePosition | null,
  slides: ReadonlyArray<RemoteSlide>
): RemotePosition | null {
  if (position === null) return null;
  const index = clampIndex(position.index, slides.length);
  if (index === null) return null;
  return { index, step: clampStep(position.step, revealStepCount(slides[index])) };
}

function clampIndex(index: number, total: number): number | null {
  if (total === 0) return null;
  return Math.max(0, Math.min(Math.trunc(index), total - 1));
}

function slideFraction(manifest: Manifest, currentIndex: number | null): number {
  if (currentIndex == null) return 0;
  return slideProgress(manifest.slides, currentIndex);
}

function chasePercent(ratio: number): number {
  return Math.round(clamp01(ratio) * 10_000) / 100;
}

function setChaseMarker(element: HTMLElement, ratio: number): void {
  const percent = chasePercent(ratio);
  element.style.left = `${percent}%`;
  element.style.transform = `translateX(${-percent}%)`;
}

function setChaseFill(element: HTMLElement, ratio: number): void {
  element.style.width = `${chasePercent(ratio)}%`;
}

function setText(root: HTMLElement, key: string, value: string): void {
  const element = root.querySelector<HTMLElement>(`[data-peitho-remote="${key}"]`);
  if (element != null) element.textContent = value;
}

function slideTitle(title: string | undefined): string {
  return title == null || title.length === 0 ? "Untitled slide" : title;
}

function validPlannedDurationMs(manifest: Manifest): number | null {
  const plannedDurationMs = manifest.plannedDurationMs;
  return plannedDurationMs != null && isValidDurationMs(plannedDurationMs)
    ? plannedDurationMs
    : null;
}

export function expectedElapsedAtSlide(manifest: Manifest, index: number): number | null {
  const plannedDurationMs = validPlannedDurationMs(manifest);
  if (plannedDurationMs == null) return null;
  const requestedIndex = Number.isFinite(index) ? Math.trunc(index) : 0;
  if (requestedIndex <= 0) return 0;
  if (requestedIndex >= manifest.slides.length) return plannedDurationMs;
  const sectionIndex = sectionIndexForSlide(manifest.sections, requestedIndex);
  if (sectionIndex < 0) {
    const count = Math.max(1, presentedCount(manifest.slides));
    return (plannedDurationMs * presentedBefore(manifest.slides, requestedIndex)) / count;
  }
  let elapsed = 0;
  for (let i = 0; i < sectionIndex; i += 1) {
    elapsed += manifest.sections[i].plannedDurationMs;
  }
  const section = manifest.sections[sectionIndex];
  const slides = manifest.slides.slice(section.startIndex, section.endIndex + 1);
  const count = presentedCount(slides);
  const fraction =
    count === 0 ? 0 : presentedBefore(slides, requestedIndex - section.startIndex) / count;
  return elapsed + section.plannedDurationMs * fraction;
}

export function remotePaceState(
  manifest: Manifest,
  index: number,
  elapsedMs: number,
  running: boolean
): RemotePaceState | null {
  const expectedStart = expectedElapsedAtSlide(manifest, index);
  const expectedEnd = expectedElapsedAtSlide(manifest, index + 1);
  if (expectedStart == null || expectedEnd == null) return null;
  if (!running) {
    return elapsedMs > 0 ? { kind: "paused", label: "Paused" } : null;
  }
  const plannedDurationMs = validPlannedDurationMs(manifest);
  if (plannedDurationMs != null && isOverrun(elapsedMs, plannedDurationMs)) {
    return {
      kind: "overrun",
      label: `+${formatMinuteSeconds(elapsedMs - plannedDurationMs)} over`
    };
  }
  if (elapsedMs < expectedStart) {
    return {
      kind: "ahead",
      label: `${formatMinuteSeconds(expectedStart - elapsedMs)} ahead`
    };
  }
  if (elapsedMs <= expectedEnd) {
    return { kind: "onpace", label: "on pace" };
  }
  return {
    kind: "behind",
    label: `${formatMinuteSeconds(elapsedMs - expectedEnd)} behind`
  };
}

function currentTimerElapsedMs(timer: RemoteTimerAnchor | null, now: number): number {
  if (timer == null) return 0;
  return Math.max(0, timer.elapsedMs + (timer.running ? now - timer.receivedAtMs : 0));
}

function timerVisualState(timer: RemoteTimerAnchor | null, elapsedMs: number): TimerVisualState {
  if (timer == null || (!timer.running && elapsedMs === 0)) return "stopped";
  return timer.running ? "running" : "paused";
}

function playpauseActionFor(state: TimerVisualState): TimerControlDetail["action"] {
  if (state === "running") return "pause";
  if (state === "paused") return "resume";
  return "start";
}

function timerAriaLabel(state: TimerVisualState): string {
  if (state === "running") return "Pause timer";
  if (state === "paused") return "Resume timer";
  return "Start timer";
}

function nextTimerStateForAction(
  action: TimerControlDetail["action"],
  current: RemoteTimerAnchor | null,
  now: number
): RemoteTimerAnchor | null {
  const elapsedMs = currentTimerElapsedMs(current, now);
  const state = timerVisualState(current, elapsedMs);
  if (action === "start") {
    if (state !== "stopped") return null;
    return { running: true, elapsedMs: 0, receivedAtMs: now };
  }
  if (action === "pause") {
    if (state !== "running") return null;
    return { running: false, elapsedMs, receivedAtMs: now };
  }
  if (action === "resume") {
    if (state !== "paused") return null;
    return { running: true, elapsedMs, receivedAtMs: now };
  }
  return { running: false, elapsedMs: 0, receivedAtMs: now };
}

function paneViewport(pane: HTMLElement): () => { width: number; height: number } {
  return () => ({
    width: pane.clientWidth,
    height: pane.clientHeight
  });
}
