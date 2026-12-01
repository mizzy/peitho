import { afterEach, expect, it, vi } from "vitest";
import type { Manifest } from "../../../bindings/Manifest";
import type { Notes } from "../../../bindings/Notes";
import {
  createDimmableRow,
  expectedElapsedAtSlide,
  installRemoteControls,
  mountRemoteView,
  remotePaceState,
  type RemoteView
} from "../src/remote";
import type { PresentShell, ShellOptions } from "../src/shell";
import type { SyncChannel } from "../src/sync";

type MockChannel = SyncChannel & {
  sent: unknown[];
  closed: boolean;
  deliver(message: unknown): void;
};

function okJson(value: unknown): Response {
  return { ok: true, status: 200, json: async () => value } as Response;
}

function fail(status: number): Response {
  return { ok: false, status, json: async () => ({}) } as Response;
}

function manifestWithSlides(
  slides: Array<{ key: string; skip?: boolean; title?: string; revealSteps?: number }>,
  overrides: Partial<Manifest> = {}
): Manifest {
  return {
    version: 1,
    peithoVersion: "0.1.0",
    title: "Remote Demo",
    slideCount: slides.length,
    plannedDurationMs: null,
    aspectRatio: "16:9",
    canvasWidth: 1280,
    canvasHeight: 720,
    sections: [],
    slides: slides.map((slide, index) => ({
      index,
      key: slide.key,
      src: `slides/${String(index).padStart(3, "0")}-${slide.key}.html`,
      hasNotes: false,
      skip: slide.skip ?? false,
      revealSteps: slide.revealSteps ?? 0,
      text: { title: slide.title ?? "", body: "", code: "" }
    })),
    images: [],
    ...overrides
  };
}

function fetchManifest(manifest: Manifest, notes: Notes = { version: 1, notes: {} }): typeof fetch {
  return vi.fn(async (url: string) => {
    if (url === "manifest.json") return okJson(manifest);
    if (url === "notes.json") return okJson(notes);
    return fail(404);
  }) as typeof fetch;
}

function mockChannel(): MockChannel {
  const channel: MockChannel = {
    sent: [],
    closed: false,
    onmessage: null,
    postMessage(message: unknown) {
      this.sent.push(message);
    },
    close() {
      this.closed = true;
    },
    deliver(message: unknown) {
      this.onmessage?.({ data: message });
    }
  };
  return channel;
}

const cleanups: Array<() => void> = [];
const views: RemoteView[] = [];

afterEach(() => {
  while (cleanups.length > 0) cleanups.pop()?.();
  while (views.length > 0) views.pop()?.destroy();
  document.body.replaceChildren();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function button(root: HTMLElement, action: "prev" | "next"): HTMLButtonElement {
  const el = root.querySelector<HTMLButtonElement>(`[data-peitho-action="${action}"]`);
  if (el == null) throw new Error(`missing ${action} button`);
  return el;
}

function startRemoteForTest(
  manifest: Manifest,
  channel = mockChannel(),
  options: {
    notes?: Notes;
    mountPresentShell?: (options: ShellOptions) => Promise<PresentShell>;
    autoSync?: boolean;
    reload?: () => void;
  } = {}
): { root: HTMLElement; channel: MockChannel; loaded: Promise<RemoteView> } {
  const root = document.createElement("main");
  document.body.appendChild(root);
  const loaded = mountRemoteView({
    root,
    manifestUrl: "manifest.json",
    notesUrl: "notes.json",
    fetcher: fetchManifest(manifest, options.notes),
    channelFactory: () => channel,
    syncChannelFactory: () => channel,
    mountPresentShell: options.mountPresentShell ?? mockMountPresentShell(),
    window,
    document,
    bus: window,
    reload: options.reload
  }).then((view) => {
    views.push(view);
    if (options.autoSync !== false) channel.deliver({ synced: true });
    return view;
  });
  return { root, channel, loaded };
}

async function mountRemoteForTest(
  ...args: Parameters<typeof startRemoteForTest>
): Promise<{ root: HTMLElement; channel: MockChannel; view: RemoteView }> {
  const { root, channel, loaded } = startRemoteForTest(...args);
  const view = await loaded;
  return { root, channel, view };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<T>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, resolve, reject };
}

function delayedPreview() {
  const pending = deferred<PresentShell>();
  const mount = vi.fn((_options: ShellOptions) => pending.promise);
  let shell: Promise<PresentShell> | undefined;
  return {
    mount,
    reject: pending.reject,
    async finish(navigations: unknown[] = []): Promise<PresentShell | undefined> {
      const options = mount.mock.calls[0]?.[0];
      if (options == null) return;
      shell ??= mockMountPresentShell(navigations)(options);
      const mounted = await shell;
      pending.resolve(mounted);
      return mounted;
    }
  };
}

function mockMountPresentShell(navigations: unknown[] = []): (options: ShellOptions) => Promise<PresentShell> {
  return vi.fn(async (options: ShellOptions) => {
    const marker = document.createElement("div");
    marker.dataset.previewShell = "mounted";
    options.root.append(marker);
    const onNavigate = (event: Event): void => {
      navigations.push((event as CustomEvent).detail);
    };
    options.bus?.addEventListener("peitho:navigate", onNavigate);
    return {
      manifest: options.manifest ?? null,
      currentIndex: 0,
      currentStep: 0,
      navigate: vi.fn(),
      elapsedMs: () => 0,
      isPaused: () => false,
      startedAt: () => null,
      adoptTimerState: vi.fn(),
      destroy: vi.fn(() => {
        options.bus?.removeEventListener("peitho:navigate", onNavigate);
        marker.remove();
      })
    };
  });
}

it("delayed preview cleanup is safe before mounting", async () => {
  const preview = delayedPreview();

  await expect(preview.finish()).resolves.toBeUndefined();
  expect(preview.mount).not.toHaveBeenCalled();
});

it("enables synced remote controls while the preview mount is pending", async () => {
  const preview = delayedPreview();
  const { root, channel, loaded } = startRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end" }]),
    mockChannel(),
    { mountPresentShell: preview.mount, autoSync: false }
  );

  try {
    await vi.waitFor(() => expect(preview.mount).toHaveBeenCalledOnce());
    expect(button(root, "next").disabled).toBe(true);
    channel.deliver({ synced: true });
    expect(button(root, "next").disabled).toBe(false);
    button(root, "next").click();
    expect(channel.sent).toEqual([{ index: 1, step: 0 }]);
    expect((await loaded).currentIndex).toBe(1);
  } finally {
    await preview.finish();
    await loaded;
  }
});

it("replays the current position when the preview mount finishes", async () => {
  const preview = delayedPreview();
  const { root, channel, loaded } = startRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end", revealSteps: 3 }]),
    mockChannel(),
    { mountPresentShell: preview.mount, autoSync: false }
  );
  const navigations: unknown[] = [];

  try {
    await vi.waitFor(() => expect(preview.mount).toHaveBeenCalledOnce());
    channel.deliver({ synced: true });
    channel.deliver({ index: 1, step: 2 });
    button(root, "next").click();
    expect(channel.sent).toEqual([{ index: 1, step: 3 }]);

    await preview.finish(navigations);
    await vi.waitFor(() => expect(navigations.at(-1)).toEqual({ to: { index: 1, step: 3 } }));
  } finally {
    await preview.finish();
    await loaded;
  }
});

it("replays the scrubbed position when the preview mount finishes", async () => {
  const preview = delayedPreview();
  const { root, channel, loaded } = startRemoteForTest(scrubDeck(), mockChannel(), {
    mountPresentShell: preview.mount,
    autoSync: false
  });
  const navigations: unknown[] = [];

  try {
    await vi.waitFor(() => expect(preview.mount).toHaveBeenCalledOnce());
    channel.deliver({ synced: true });
    chaseRow(root).dispatchEvent(scrubEvent("pointerdown", 200));
    expect(text(root, "title")).toBe("Delta");

    await preview.finish(navigations);
    await vi.waitFor(() => expect(navigations.at(-1)).toEqual({ to: { index: 3, step: 0 } }));
    expect(channel.sent).toEqual([]);
  } finally {
    await preview.finish();
    await loaded;
  }
});

it("destroys a preview shell that mounts after the remote is destroyed", async () => {
  const preview = delayedPreview();
  const { loaded } = startRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end" }]),
    mockChannel(),
    { mountPresentShell: preview.mount }
  );
  let view: RemoteView | undefined;
  void loaded.then((loadedView) => {
    view = loadedView;
  });

  try {
    await vi.waitFor(() => expect(view).toBeDefined());
    view!.destroy();
    const shell = await preview.finish();
    await vi.waitFor(() => expect(shell?.destroy).toHaveBeenCalledOnce());
    view!.destroy();
    expect(shell?.destroy).toHaveBeenCalledOnce();
  } finally {
    await preview.finish();
    await loaded;
  }
});

it("keeps synced controls working and logs a preview mount rejection without replacing its content", async () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => undefined);
  const preview = delayedPreview();
  const { root, channel, loaded } = startRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end" }]),
    mockChannel(),
    { mountPresentShell: preview.mount, autoSync: false }
  );

  await vi.waitFor(() => expect(preview.mount).toHaveBeenCalledOnce());
  const previewRoot = root.querySelector<HTMLElement>('[data-peitho-remote="preview"]')!;
  const content = document.createElement("p");
  content.textContent = "Shell-owned preview content";
  previewRoot.appendChild(content);
  channel.deliver({ synced: true });
  preview.reject(new Error("mirror unavailable"));
  await loaded;
  await vi.waitFor(() => {
    expect(error).toHaveBeenCalledWith(expect.stringContaining("mirror unavailable"));
  });

  expect(Array.from(previewRoot.childNodes)).toEqual([content]);
  expect(root.classList).not.toContain("peitho-remote-error");
  expect(button(root, "next").disabled).toBe(false);
  button(root, "next").click();
  expect(channel.sent).toEqual([{ index: 1, step: 0 }]);
});

it("remote buttons dispatch navigate request events only", () => {
  const root = document.createElement("main");
  const bus = new EventTarget();
  const requests: unknown[] = [];
  bus.addEventListener("peitho:navigate", (event) => {
    requests.push((event as CustomEvent).detail);
  });
  cleanups.push(installRemoteControls({ root, document, bus }));

  button(root, "prev").disabled = false;
  button(root, "next").disabled = false;
  button(root, "prev").click();
  button(root, "next").click();

  expect(requests).toEqual([{ to: "prev" }, { to: "next" }]);
});

it("remote action buttons wrap labels and keep directional child order", () => {
  const root = document.createElement("main");
  cleanups.push(installRemoteControls({ root, document, bus: new EventTarget() }));

  const prev = button(root, "prev");
  const next = button(root, "next");
  const prevArrow = prev.querySelector(".peitho-remote-action-arrow");
  const nextArrow = next.querySelector(".peitho-remote-action-arrow");
  const prevLabel = prev.querySelector(".peitho-remote-action-label");
  const nextLabel = next.querySelector(".peitho-remote-action-label");

  expect(prevLabel?.textContent).toBe("Previous");
  expect(nextLabel?.textContent).toBe("Next");
  expect(prevArrow?.getAttribute("aria-hidden")).toBe("true");
  expect(nextArrow?.getAttribute("aria-hidden")).toBe("true");
  expect(Array.from(prev.children)).toEqual([prevArrow, prevLabel]);
  expect(Array.from(next.children)).toEqual([nextLabel, nextArrow]);
});

it("remote controls mount disabled before the synced event arrives", () => {
  const root = document.createElement("main");
  cleanups.push(installRemoteControls({ root, document, bus: new EventTarget() }));

  expect(button(root, "prev").disabled).toBe(true);
  expect(button(root, "next").disabled).toBe(true);
  expect(root.querySelector<HTMLButtonElement>('[data-peitho-action="timer"]')?.disabled).toBe(
    true
  );
  expect(
    root.querySelector<HTMLButtonElement>('[data-peitho-action="timer-reset"]')?.disabled
  ).toBe(true);
});

it("remote controls compose dimmable rows and actions in fixed order", () => {
  const root = document.createElement("main");
  cleanups.push(installRemoteControls({ root, document, bus: new EventTarget() }));

  const row = createDimmableRow(document, "section", "peitho-test-row");
  expect(row.classList).toContain("peitho-remote-dim-on-end");
  expect(row.classList).toContain("peitho-test-row");

  const container = root.querySelector<HTMLElement>(".peitho-remote");
  if (container == null) throw new Error("missing remote container");
  const preview = root.querySelector<HTMLElement>('[data-peitho-remote="preview"]');
  const titlebar = root.querySelector<HTMLElement>(".peitho-remote-titlebar");
  const chase = root.querySelector<HTMLElement>('[data-peitho-remote="chase"]');
  const pace = root.querySelector<HTMLElement>(".peitho-remote-pace");
  const notesPanel = root.querySelector<HTMLElement>(".peitho-remote-notes");
  const pointerMode = root.querySelector<HTMLElement>('[data-peitho-remote="pointer-mode"]');
  const actions = root.querySelector<HTMLElement>(".peitho-remote-actions");
  const dimmableRows = [preview, titlebar, chase, pace, notesPanel, pointerMode];

  expect(Array.from(container.children)).toEqual([
    preview,
    titlebar,
    chase,
    pace,
    notesPanel,
    pointerMode,
    actions
  ]);
  expect(dimmableRows).toHaveLength(6);
  for (const element of dimmableRows) {
    expect(element?.classList).toContain("peitho-remote-dim-on-end");
  }
  expect(actions?.classList).not.toContain("peitho-remote-dim-on-end");
});

it("remote controller resolves next and prev across skipped slides and posts absolute indexes", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "skip", skip: true }, { key: "end" }])
  );

  button(root, "next").click();
  channel.deliver({ index: 2, step: 0 });
  button(root, "prev").click();

  expect(channel.sent).toEqual([
    { index: 2, step: 0 },
    { index: 0, step: 0 }
  ]);
});

it("remote resolves reveal steps locally and posts absolute index step targets", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([
      { key: "intro", revealSteps: 2 },
      { key: "skip", skip: true, revealSteps: 4 },
      { key: "end", revealSteps: 1 }
    ])
  );

  button(root, "next").click();
  button(root, "next").click();
  button(root, "next").click();
  channel.deliver({ index: 2, step: 0 });
  button(root, "prev").click();

  expect(channel.sent).toEqual([
    { index: 0, step: 1 },
    { index: 0, step: 2 },
    { index: 2, step: 0 },
    { index: 0, step: 2 }
  ]);
});

it("remote preview mirrors the current reveal step", async () => {
  const previewNavigations: unknown[] = [];
  const { channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro", revealSteps: 2 }]),
    mockChannel(),
    { mountPresentShell: mockMountPresentShell(previewNavigations) }
  );

  channel.deliver({ index: 0, step: 1 });

  expect(previewNavigations.at(-1)).toEqual({ to: { index: 0, step: 1 } });
});

it("remote disables previous and next at reveal-step boundaries", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro", revealSteps: 2 }, { key: "end", revealSteps: 1 }])
  );

  expect(button(root, "prev").disabled).toBe(true);
  expect(button(root, "next").disabled).toBe(false);

  channel.deliver({ index: 1, step: 0 });
  expect(button(root, "prev").disabled).toBe(false);
  expect(button(root, "next").disabled).toBe(false);

  channel.deliver({ index: 1, step: 1 });
  expect(button(root, "prev").disabled).toBe(false);
  expect(button(root, "next").disabled).toBe(true);
});

it("remote controls are disabled and silent before the initial sync snapshot is applied", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end" }]),
    mockChannel(),
    { autoSync: false }
  );

  expect(button(root, "prev").disabled).toBe(true);
  expect(button(root, "next").disabled).toBe(true);
  expect(root.querySelector<HTMLButtonElement>('[data-peitho-action="timer"]')?.disabled).toBe(
    true
  );
  expect(
    root.querySelector<HTMLButtonElement>('[data-peitho-action="timer-reset"]')?.disabled
  ).toBe(true);

  button(root, "next").click();
  root.querySelector<HTMLButtonElement>('[data-peitho-action="timer"]')?.click();
  root.querySelector<HTMLButtonElement>('[data-peitho-action="timer-reset"]')?.click();
  window.dispatchEvent(new CustomEvent("peitho:navigate", { detail: { to: "next" } }));
  window.dispatchEvent(
    new CustomEvent("peitho:timercontrol", { detail: { action: "start" } })
  );
  window.dispatchEvent(
    new CustomEvent("peitho:timercontrol", { detail: { action: "reset" } })
  );

  expect(channel.sent).toEqual([]);
});

it("remote controls enable after synced replay is reported", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end" }]),
    mockChannel(),
    { autoSync: false }
  );

  channel.deliver({ synced: true });

  expect(button(root, "prev").disabled).toBe(true);
  expect(button(root, "next").disabled).toBe(false);
  expect(root.querySelector<HTMLButtonElement>('[data-peitho-action="timer"]')?.disabled).toBe(
    false
  );
  expect(
    root.querySelector<HTMLButtonElement>('[data-peitho-action="timer-reset"]')?.disabled
  ).toBe(true);
  button(root, "next").click();
  expect(channel.sent).toEqual([{ index: 1, step: 0 }]);
});

it("remote controller transitions from loading to active to read-only ended", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end" }]),
    mockChannel(),
    { autoSync: false }
  );

  const timer = root.querySelector<HTMLButtonElement>('[data-peitho-action="timer"]');
  const reset = root.querySelector<HTMLButtonElement>('[data-peitho-action="timer-reset"]');
  const container = root.querySelector<HTMLElement>(".peitho-remote");

  expect(container?.dataset.peithoEnded).toBe("false");
  expect(button(root, "prev").disabled).toBe(true);
  expect(button(root, "next").disabled).toBe(true);
  expect(timer?.disabled).toBe(true);
  expect(reset?.disabled).toBe(true);

  channel.deliver({ synced: true });

  expect(container?.dataset.peithoEnded).toBe("false");
  expect(button(root, "prev").disabled).toBe(true);
  expect(button(root, "next").disabled).toBe(false);
  expect(timer?.disabled).toBe(false);
  expect(reset?.disabled).toBe(true);

  channel.deliver({ close: true });

  expect(container?.dataset.peithoEnded).toBe("true");
  expect(button(root, "prev").disabled).toBe(true);
  expect(button(root, "next").disabled).toBe(true);
  expect(timer?.disabled).toBe(true);
  expect(reset?.disabled).toBe(true);

  channel.deliver({ synced: true });

  expect(container?.dataset.peithoEnded).toBe("true");
  expect(button(root, "prev").disabled).toBe(true);
  expect(button(root, "next").disabled).toBe(true);
  expect(timer?.disabled).toBe(true);
  expect(reset?.disabled).toBe(true);
});

it("remote controller advances optimistically across rapid taps", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "middle" }, { key: "end" }])
  );

  button(root, "next").click();
  button(root, "next").click();

  expect(channel.sent).toEqual([
    { index: 1, step: 0 },
    { index: 2, step: 0 }
  ]);
});

it("remote controller treats a null replay index as the first non-skipped slide", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "skip", skip: true }, { key: "intro" }, { key: "end" }])
  );

  expect(root.querySelector('[data-peitho-remote="counter"]')?.textContent).toBe("2 / 3");
  button(root, "next").click();

  expect(channel.sent).toEqual([{ index: 2, step: 0 }]);
});

it("remote renders preview title section notes and section-aware chase chrome", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_000);
  const previewNavigations: unknown[] = [];
  const manifest = manifestWithSlides(
    [
      { key: "intro", title: "Opening" },
      { key: "arch", title: "Architecture" },
      { key: "end", title: "Summary" }
    ],
    {
      plannedDurationMs: 90_000,
      sections: [
        { name: "Intro", startIndex: 0, endIndex: 0, plannedDurationMs: 30_000 },
        { name: "Architecture", startIndex: 1, endIndex: 2, plannedDurationMs: 60_000 }
      ]
    }
  );
  const { root, channel } = await mountRemoteForTest(manifest, mockChannel(), {
    notes: { version: 1, notes: { arch: "Use the typed shell.\nNo shortcuts." } },
    mountPresentShell: mockMountPresentShell(previewNavigations)
  });

  channel.deliver({ index: 1, step: 0 });
  channel.deliver({
    timer: { running: true, elapsedMs: 20_000, atMs: 1_000_000 },
    nowMs: 1_005_000
  });

  expect(root.querySelector('[data-preview-shell="mounted"]')).not.toBeNull();
  expect(previewNavigations.at(-1)).toEqual({ to: { index: 1, step: 0 } });
  expect(root.querySelector('[data-peitho-remote="title"]')?.textContent).toBe("Architecture");
  expect(root.querySelector('[data-peitho-remote="counter"]')?.textContent).toBe("2 / 3");
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="chase-fill"]')?.style.width).toBe(
    "27.78%"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-rabbit"]')?.style.left).toBe(
    "50%"
  );
  expect(
    root.querySelector<HTMLElement>('[data-peitho-remote="marker-rabbit"]')?.style.transform
  ).toBe("translateX(-50%)");
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]')?.style.left).toBe(
    "27.78%"
  );
  expect(
    root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]')?.style.transform
  ).toBe("translateX(-27.78%)");
  const section = root.querySelector<HTMLElement>('[data-peitho-remote="section"]');
  expect(section?.textContent).toBe("Architecture · slide 1 / 2 in section");
  expect(section?.classList).toContain("peitho-remote-dim-on-end");
  expect(section?.nextElementSibling).toBe(root.querySelector(".peitho-remote-notes"));
  expect(root.querySelector('[data-peitho-remote="notes"]')?.textContent).toBe(
    "Use the typed shell.\nNo shortcuts."
  );
  expect(root.querySelector('[data-peitho-remote="elapsed"]')?.textContent).toBe("0:25");
  expect(root.querySelector('[data-peitho-remote="planned"]')?.textContent).toBe("1:30");
  expect(root.querySelector('[data-peitho-remote="pace-delta"]')?.textContent).toBe(
    "0:05 ahead"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="pace-delta"]')?.dataset.peithoPace).toBe(
    "ahead"
  );
});

it("remote removes the section line when the current slide is outside every section", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "appendix" }], {
      sections: [{ name: "Intro", startIndex: 0, endIndex: 0, plannedDurationMs: 30_000 }]
    })
  );

  expect(root.querySelector('[data-peitho-remote="section"]')?.textContent).toBe(
    "Intro · slide 1 / 1 in section"
  );

  channel.deliver({ index: 1, step: 0 });

  expect(root.querySelector('[data-peitho-remote="section"]')).toBeNull();
});

it("remote mounts with empty notes placeholders when notes fetch fails", async () => {
  const manifest = manifestWithSlides([
    { key: "intro", title: "Intro" },
    { key: "details", title: "Details" }
  ]);
  const channel = mockChannel();
  const error = vi.fn();
  const fetcher = vi.fn(async (url: string) => {
    if (url === "manifest.json") return okJson(manifest);
    if (url === "notes.json") throw new Error("offline");
    return fail(404);
  }) as typeof fetch;
  const root = document.createElement("main");
  document.body.appendChild(root);
  const view = await mountRemoteView({
    root,
    manifestUrl: "manifest.json",
    notesUrl: "notes.json",
    fetcher,
    channelFactory: () => channel,
    syncChannelFactory: () => channel,
    mountPresentShell: mockMountPresentShell(),
    window,
    document,
    bus: window,
    console: { error }
  });
  views.push(view);
  channel.deliver({ synced: true });

  expect(root.querySelector(".peitho-remote")).not.toBeNull();
  expect(root.querySelector('[data-preview-shell="mounted"]')).not.toBeNull();
  expect(root.querySelector('[data-peitho-remote="notes"]')?.textContent).toBe(
    "No notes for this slide"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="notes"]')?.dataset.peithoEmpty).toBe(
    "true"
  );

  channel.deliver({ index: 1, step: 0 });

  expect(root.querySelector('[data-peitho-remote="title"]')?.textContent).toBe("Details");
  expect(root.querySelector('[data-peitho-remote="notes"]')?.textContent).toBe(
    "No notes for this slide"
  );
  expect(error).toHaveBeenCalledTimes(1);
  expect(error).toHaveBeenCalledWith("Failed to load notes.json: offline");
});

it("remote omits planned rows when the deck has no time", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro", title: "Intro" }, { key: "end", title: "End" }])
  );
  channel.deliver({ index: 1, step: 0 });

  expect(root.querySelector<HTMLElement>('[data-peitho-remote="planned"]')?.hidden).toBe(true);
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="pace-delta"]')?.hidden).toBe(true);
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-rabbit"]')?.hidden).toBe(true);
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]')?.hidden).toBe(true);
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="chase"]')?.dataset.peithoChase).toBe(
    "slide"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="chase-fill"]')?.style.width).toBe(
    "100%"
  );
  expect(root.querySelector('[data-peitho-remote="section"]')).toBeNull();
  expect(root.querySelector('[data-peitho-remote="elapsed"]')?.textContent).toBe("0:00");
  expect(root.querySelector<HTMLButtonElement>('[data-peitho-action="timer"]')).not.toBeNull();
});

it("remote disables previous and next based on first and last non-skipped slides", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([
      { key: "intro" },
      { key: "skip", skip: true },
      { key: "middle" },
      { key: "backup", skip: true }
    ])
  );

  expect(button(root, "prev").disabled).toBe(true);
  expect(button(root, "next").disabled).toBe(false);

  channel.deliver({ index: 2, step: 0 });
  expect(button(root, "prev").disabled).toBe(false);
  expect(button(root, "next").disabled).toBe(true);
});

it("remote timer button emits requests while the bridge posts absolute timer states", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_000);
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides(
      [{ key: "intro", title: "Intro" }, { key: "end", title: "End" }],
      { plannedDurationMs: 60_000 }
    )
  );
  const requests: unknown[] = [];
  const onTimerControl = (event: Event): void => {
    requests.push((event as CustomEvent).detail);
  };
  window.addEventListener("peitho:timercontrol", onTimerControl);
  cleanups.push(() => window.removeEventListener("peitho:timercontrol", onTimerControl));
  const timer = root.querySelector<HTMLButtonElement>('[data-peitho-action="timer"]')!;

  timer.click();
  vi.setSystemTime(3_500);
  timer.click();
  expect(root.querySelector('[data-peitho-remote="pace-delta"]')?.textContent).toBe("Paused");
  timer.click();

  expect(requests).toEqual([{ action: "start" }, { action: "pause" }, { action: "resume" }]);
  expect(channel.sent).toEqual([
    { timer: { running: true, elapsedMs: 0 } },
    { timer: { running: false, elapsedMs: 2500 } },
    { timer: { running: true, elapsedMs: 2500 } }
  ]);
});

it("remote reset button emits a reset request and bridge posts zero timer state", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_000);
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides(
      [{ key: "intro", title: "Intro" }, { key: "end", title: "End" }],
      { plannedDurationMs: 60_000 }
    )
  );
  const requests: unknown[] = [];
  const onTimerControl = (event: Event): void => {
    requests.push((event as CustomEvent).detail);
  };
  window.addEventListener("peitho:timercontrol", onTimerControl);
  cleanups.push(() => window.removeEventListener("peitho:timercontrol", onTimerControl));
  const timer = root.querySelector<HTMLButtonElement>('[data-peitho-action="timer"]')!;
  const reset = root.querySelector<HTMLButtonElement>('[data-peitho-action="timer-reset"]')!;

  expect(reset.disabled).toBe(true);
  expect(reset.getAttribute("aria-label")).toBe("Reset timer");
  expect(reset.textContent).toBe("↺");

  timer.click();
  expect(reset.disabled).toBe(false);
  vi.setSystemTime(3_500);
  reset.click();

  expect(requests).toEqual([{ action: "start" }, { action: "reset" }]);
  expect(channel.sent).toEqual([
    { timer: { running: true, elapsedMs: 0 } },
    { timer: { running: false, elapsedMs: 0 } }
  ]);
  expect(timer.querySelector('[data-peitho-icon="play"]')).not.toBeNull();
  expect(root.querySelector('[data-peitho-remote="elapsed"]')?.textContent).toBe("0:00");
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="pace-delta"]')?.hidden).toBe(true);
  expect(reset.disabled).toBe(true);
});

it("remote timer states render stopped running and paused rows", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_000);
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides(
      [{ key: "intro", title: "Intro" }, { key: "end", title: "End" }],
      { plannedDurationMs: 60_000 }
    )
  );
  const timer = root.querySelector<HTMLButtonElement>('[data-peitho-action="timer"]')!;

  expect(timer.querySelector('[data-peitho-icon="play"]')).not.toBeNull();
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="pace-delta"]')?.hidden).toBe(true);
  expect(root.querySelector<HTMLButtonElement>('[data-peitho-action="timer-reset"]')?.disabled).toBe(
    true
  );

  channel.deliver({
    timer: { running: true, elapsedMs: 35_000, atMs: 10_000 },
    nowMs: 10_000
  });
  expect(timer.querySelector('[data-peitho-icon="pause"]')).not.toBeNull();
  expect(root.querySelector<HTMLButtonElement>('[data-peitho-action="timer-reset"]')?.disabled).toBe(
    false
  );
  expect(root.querySelector('[data-peitho-remote="pace-delta"]')?.textContent).toContain("behind");
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-rabbit"]')?.style.left).toBe(
    "0%"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]')?.style.left).toBe(
    "58.33%"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="chase-fill"]')?.style.width).toBe(
    "58.33%"
  );

  channel.deliver({
    timer: { running: false, elapsedMs: 20_000, atMs: 10_000 },
    nowMs: 10_000
  });
  expect(timer.querySelector('[data-peitho-icon="play"]')).not.toBeNull();
  expect(root.querySelector('[data-peitho-remote="pace-delta"]')?.textContent).toBe("Paused");
  expect(root.querySelector<HTMLButtonElement>('[data-peitho-action="timer-reset"]')?.disabled).toBe(
    false
  );
});

it("remote chase renders on-pace behind and overrun states", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_000);
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides(
      [{ key: "intro", title: "Intro" }, { key: "middle", title: "Middle" }, { key: "end" }],
      { plannedDurationMs: 60_000 }
    )
  );

  channel.deliver({ index: 1, step: 0 });
  channel.deliver({
    timer: { running: true, elapsedMs: 25_000, atMs: 10_000 },
    nowMs: 10_000
  });

  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-rabbit"]')?.style.left).toBe(
    "50%"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]')?.style.left).toBe(
    "41.67%"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="chase-fill"]')?.style.width).toBe(
    "41.67%"
  );
  expect(root.querySelector('[data-peitho-remote="pace-delta"]')?.textContent).toBe(
    "on pace"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="pace-delta"]')?.dataset.peithoPace).toBe(
    "onpace"
  );

  channel.deliver({
    timer: { running: true, elapsedMs: 45_000, atMs: 10_000 },
    nowMs: 10_000
  });
  expect(root.querySelector('[data-peitho-remote="pace-delta"]')?.textContent).toBe(
    "0:05 behind"
  );

  channel.deliver({
    timer: { running: true, elapsedMs: 70_000, atMs: 10_000 },
    nowMs: 10_000
  });

  expect(root.querySelector<HTMLElement>('[data-peitho-remote="chase"]')?.classList).toContain(
    "peitho-remote-chase-overrun"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]')?.style.left).toBe(
    "100%"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="chase-fill"]')?.style.width).toBe(
    "100%"
  );
  expect(root.querySelector('[data-peitho-remote="pace-delta"]')?.textContent).toBe(
    "+0:10 over"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="pace-delta"]')?.dataset.peithoPace).toBe(
    "overrun"
  );
});

it("real preview waits for slide loading before receiving navigation and replays the current position", async () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => undefined);
  const manifest = manifestWithSlides([{ key: "intro" }, { key: "end", revealSteps: 2 }]);
  const slides = new Map<string, ReturnType<typeof deferred<Response>>>();
  const fetcher = vi.fn(async (url: string) => {
    if (url === "manifest.json") return okJson(manifest);
    if (url === "notes.json") return okJson({ version: 1, notes: {} });
    if (url === "peitho.css" || url === "fontscope.css") {
      return { ok: true, status: 200, text: async () => "" } as Response;
    }
    if (manifest.slides.some((slide) => slide.src === url)) {
      const pending = deferred<Response>();
      slides.set(url, pending);
      return pending.promise;
    }
    return fail(404);
  }) as typeof fetch;
  const root = document.createElement("main");
  document.body.appendChild(root);
  const channel = mockChannel();
  const view = await mountRemoteView({
    root,
    fetcher,
    channelFactory: () => channel,
    window,
    document,
    bus: window
  });
  views.push(view);

  const resolveSlides = (): void => {
    for (const pending of slides.values()) {
      pending.resolve({
        ok: true,
        status: 200,
        text: async () => '<section><p data-reveal-step="1">One</p><p data-reveal-step="2">Two</p></section>'
      } as Response);
    }
  };
  try {
    await vi.waitFor(() => expect(slides.size).toBe(manifest.slides.length));
    expect(root.querySelectorAll(".peitho-slide")).toHaveLength(0);
    channel.deliver({ synced: true });
    channel.deliver({ index: 1, step: 0 });
    button(root, "next").click();
    expect(channel.sent).toEqual([{ index: 1, step: 1 }]);
    expect(error).not.toHaveBeenCalled();
    resolveSlides();
    await vi.waitFor(() => {
      const visible = root.querySelector<HTMLElement>(".peitho-slide:not([hidden])");
      expect(visible?.dataset.slideKey).toBe("end");
      expect(visible?.shadowRoot?.querySelector('[data-reveal-step="1"]')?.hasAttribute(
        "data-reveal-hidden"
      )).toBe(false);
      expect(visible?.shadowRoot?.querySelector('[data-reveal-step="2"]')?.hasAttribute(
        "data-reveal-hidden"
      )).toBe(true);
    });
    expect(error).not.toHaveBeenCalled();
  } finally {
    resolveSlides();
    view.destroy();
  }
});

it("failed real preview slide loading keeps controls working without replaying navigation", async () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => undefined);
  const manifest = manifestWithSlides([{ key: "intro" }, { key: "end" }]);
  const fetcher = vi.fn(async (url: string) => {
    if (url === "manifest.json") return okJson(manifest);
    if (url === "notes.json") return okJson({ version: 1, notes: {} });
    if (url === "peitho.css" || url === "fontscope.css" || url === manifest.slides[1]!.src) {
      return { ok: true, status: 200, text: async () => "" } as Response;
    }
    return fail(404);
  }) as typeof fetch;
  const root = document.createElement("main");
  document.body.appendChild(root);
  const channel = mockChannel();
  const view = await mountRemoteView({
    root,
    fetcher,
    channelFactory: () => channel,
    window,
    document,
    bus: window
  });
  views.push(view);

  await vi.waitFor(() => {
    expect(root.querySelector('[data-peitho-remote="preview"]')?.textContent).toContain(
      `Failed to load ${manifest.slides[0]!.src}: 404`
    );
  });
  channel.deliver({ synced: true });
  expect(button(root, "next").disabled).toBe(false);
  button(root, "next").click();
  button(root, "prev").click();

  expect(channel.sent).toEqual([{ index: 1, step: 0 }, { index: 0, step: 0 }]);
  expect(root.querySelectorAll(".peitho-slide")).toHaveLength(0);
  expect(error).not.toHaveBeenCalledWith(expect.stringContaining("Unknown slide index"));
});

it("remote preview shell reuses the already loaded manifest", async () => {
  const manifest = manifestWithSlides([{ key: "intro", title: "Intro" }, { key: "end" }]);
  let manifestFetches = 0;
  const fetcher = vi.fn(async (url: string) => {
    if (url === "manifest.json") {
      manifestFetches += 1;
      if (manifestFetches > 1) return fail(500);
      return okJson(manifest);
    }
    if (url === "notes.json") return okJson({ version: 1, notes: {} });
    if (url === "peitho.css") return { ok: true, status: 200, text: async () => "" } as Response;
    if (url === "fontscope.css") return { ok: true, status: 200, text: async () => "" } as Response;
    const slide = manifest.slides.find((item) => item.src === url);
    if (slide) return { ok: true, status: 200, text: async () => "<section></section>" } as Response;
    return fail(404);
  }) as typeof fetch;
  const root = document.createElement("main");
  document.body.appendChild(root);
  const channel = mockChannel();
  const view = await mountRemoteView({
    root,
    manifestUrl: "manifest.json",
    notesUrl: "notes.json",
    fetcher,
    channelFactory: () => channel,
    syncChannelFactory: () => channel,
    window,
    document,
    bus: window
  });
  views.push(view);

  expect(root.className).not.toContain("peitho-remote-error");
  expect(manifestFetches).toBe(1);
  await vi.waitFor(() => {
    const slideHost = root.querySelector<HTMLElement>(
      '[data-peitho-remote="preview"] .peitho-slide'
    );
    expect(slideHost).not.toBeNull();
    expect(slideHost?.hasAttribute("inert")).toBe(true);
  });
});

it("remote timer interval updates turtle fill and delta in place without touching rabbit or notes", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_000);
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides(
      [{ key: "intro", title: "Intro" }, { key: "end" }],
      { plannedDurationMs: 60_000 }
    ),
    mockChannel(),
    { notes: { version: 1, notes: { intro: "Long note" } } }
  );
  const notes = root.querySelector<HTMLElement>('[data-peitho-remote="notes"]')!;
  const firstTextNode = notes.firstChild;
  const rabbit = root.querySelector<HTMLElement>('[data-peitho-remote="marker-rabbit"]')!;
  const turtle = root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]')!;
  const fill = root.querySelector<HTMLElement>('[data-peitho-remote="chase-fill"]')!;
  const delta = root.querySelector<HTMLElement>('[data-peitho-remote="pace-delta"]')!;
  channel.deliver({
    timer: { running: true, elapsedMs: 1_000, atMs: 10_000 },
    nowMs: 10_000
  });
  const rabbitLeft = rabbit.style.left;
  const turtleElement = turtle;
  const fillElement = fill;
  const deltaElement = delta;

  vi.advanceTimersByTime(1000);

  expect(notes.firstChild).toBe(firstTextNode);
  expect(notes.textContent).toBe("Long note");
  expect(rabbit.style.left).toBe(rabbitLeft);
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]')).toBe(turtleElement);
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="chase-fill"]')).toBe(fillElement);
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="pace-delta"]')).toBe(deltaElement);
  expect(turtle.style.left).toBe("3.33%");
  expect(fill.style.width).toBe("3.33%");
  expect(delta.textContent).toBe("on pace");
  expect(root.querySelector('[data-peitho-remote="elapsed"]')?.textContent).toBe("0:02");
});

it("remote chase keeps presenter-exact marker semantics on uneven sections", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_000);
  const manifest = manifestWithSlides(
    [
      { key: "s1" },
      { key: "s2" },
      { key: "s3" },
      { key: "s4" },
      { key: "s5" },
      { key: "s6" },
      { key: "s7" },
      { key: "s8" },
      { key: "s9" },
      { key: "s10" }
    ],
    {
      plannedDurationMs: 30 * 60_000,
      sections: [
        { name: "Fast", startIndex: 0, endIndex: 4, plannedDurationMs: 5 * 60_000 },
        { name: "Deep", startIndex: 5, endIndex: 9, plannedDurationMs: 25 * 60_000 }
      ]
    }
  );
  const { root, channel } = await mountRemoteForTest(manifest);

  channel.deliver({ index: 5, step: 0 });
  channel.deliver({
    timer: { running: true, elapsedMs: 8 * 60_000, atMs: 10_000 },
    nowMs: 10_000
  });

  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]')?.style.left).toBe(
    "26.67%"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="chase-fill"]')?.style.width).toBe(
    "26.67%"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-rabbit"]')?.style.left).toBe(
    "55.56%"
  );
  expect(root.querySelector('[data-peitho-remote="pace-delta"]')?.textContent).toBe(
    "on pace"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="pace-delta"]')?.dataset.peithoPace).toBe(
    "onpace"
  );
});

it("remote chase puts the last-slide rabbit at the slide goal", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides(
      [{ key: "intro" }, { key: "middle" }, { key: "end" }],
      { plannedDurationMs: 60_000 }
    )
  );

  channel.deliver({ index: 2, step: 0 });
  channel.deliver({
    timer: { running: true, elapsedMs: 60_000, atMs: 10_000 },
    nowMs: 10_000
  });

  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-rabbit"]')?.style.left).toBe(
    "100%"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]')?.style.left).toBe(
    "100%"
  );
});

it.each([null, 60_000])(
  "remote chase excludes skipped slides with planned time %s",
  async (plannedDurationMs) => {
    const { root, channel } = await mountRemoteForTest(
      manifestWithSlides(
        [
          { key: "intro" },
          { key: "middle" },
          { key: "skip", skip: true },
          { key: "end" },
          { key: "appendix", skip: true }
        ],
        { plannedDurationMs }
      )
    );
    const progress = root.querySelector<HTMLElement>(
      plannedDurationMs == null
        ? '[data-peitho-remote="chase-fill"]'
        : '[data-peitho-remote="marker-rabbit"]'
    )!;
    const property = plannedDurationMs == null ? "width" : "left";
    expect(progress.style[property]).toBe("0%");

    channel.deliver({ index: 1, step: 0 });
    expect(progress.style[property]).toBe("50%");
    channel.deliver({ index: 2, step: 0 });
    expect(progress.style[property]).toBe("50%");
    channel.deliver({ index: 3, step: 0 });
    expect(progress.style[property]).toBe("100%");
    channel.deliver({ index: 4, step: 0 });
    expect(progress.style[property]).toBe("100%");
  }
);

it("remote chase pins the single-slide rabbit at the slide goal", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_000);
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "only" }], { plannedDurationMs: 60_000 })
  );

  channel.deliver({
    timer: { running: true, elapsedMs: 15_000, atMs: 10_000 },
    nowMs: 10_000
  });

  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-rabbit"]')?.style.left).toBe(
    "100%"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]')?.style.left).toBe(
    "25%"
  );
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="chase-fill"]')?.style.width).toBe(
    "25%"
  );
});

it("remote controller no-ops at the ends", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "middle" }, { key: "end" }])
  );

  channel.deliver({ index: 2, step: 0 });
  button(root, "next").click();
  channel.deliver({ index: 0, step: 0 });
  button(root, "prev").click();

  expect(channel.sent).toEqual([]);
});

it("remote controller replays and clamps out-of-range indexes into the counter", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "middle" }, { key: "end" }])
  );

  channel.deliver({ index: 99, step: 0 });
  expect(root.querySelector('[data-peitho-remote="counter"]')?.textContent).toBe("3 / 3");

  channel.deliver({ index: -10, step: 0 });
  expect(root.querySelector('[data-peitho-remote="counter"]')?.textContent).toBe("1 / 3");
});

it("remote controller disables buttons and shows ended state on close", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end" }])
  );

  channel.deliver({ close: true });

  expect(button(root, "prev").disabled).toBe(true);
  expect(button(root, "next").disabled).toBe(true);
  expect(root.querySelector<HTMLButtonElement>('[data-peitho-action="timer"]')?.disabled).toBe(
    true
  );
  expect(
    root.querySelector<HTMLButtonElement>('[data-peitho-action="timer-reset"]')?.disabled
  ).toBe(true);
  expect(root.querySelector<HTMLElement>(".peitho-remote")?.dataset.peithoEnded).toBe("true");
  expect(root.querySelector('[data-peitho-remote="status"]')).toBeNull();
  expect(root.querySelector('[data-peitho-remote="section"]')).toBeNull();
  expect(root.querySelector<HTMLElement>('[data-peitho-remote="chase"]')?.classList).toContain(
    "peitho-remote-dim-on-end"
  );
});

it("remote ended state freezes the chase track", async () => {
  vi.useFakeTimers();
  vi.setSystemTime(1_000);
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end" }], { plannedDurationMs: 60_000 })
  );
  channel.deliver({
    timer: { running: true, elapsedMs: 10_000, atMs: 10_000 },
    nowMs: 10_000
  });
  const turtle = root.querySelector<HTMLElement>('[data-peitho-remote="marker-turtle"]')!;
  const fill = root.querySelector<HTMLElement>('[data-peitho-remote="chase-fill"]')!;
  const delta = root.querySelector<HTMLElement>('[data-peitho-remote="pace-delta"]')!;

  channel.deliver({ close: true });
  const turtleLeft = turtle.style.left;
  const fillWidth = fill.style.width;
  const deltaText = delta.textContent;
  vi.advanceTimersByTime(1000);

  expect(turtle.style.left).toBe(turtleLeft);
  expect(fill.style.width).toBe(fillWidth);
  expect(delta.textContent).toBe(deltaText);
});

it("remote controller reloads when the sync session changes", async () => {
  vi.spyOn(console, "error").mockImplementation(() => undefined);
  const reload = vi.fn();
  const { channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end" }]),
    mockChannel(),
    { reload }
  );

  channel.deliver({ sessionChanged: true });

  expect(reload).toHaveBeenCalledTimes(1);
});

it("remote controller reloads on session change while ended", async () => {
  vi.spyOn(console, "error").mockImplementation(() => undefined);
  const reload = vi.fn();
  const { channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end" }]),
    mockChannel(),
    { autoSync: false, reload }
  );

  channel.deliver({ synced: true });
  channel.deliver({ close: true });
  channel.deliver({ sessionChanged: true });

  expect(reload).toHaveBeenCalledTimes(1);
});

it("remote controller does not reload on ordinary sync messages", async () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => undefined);
  const reload = vi.fn();
  const { channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end" }]),
    mockChannel(),
    { reload }
  );

  channel.deliver({ index: 1, step: 0 });
  channel.deliver({ swapped: true });
  channel.deliver({ generation: 2, session: "preview-session" });
  channel.deliver({ buildError: "broken build" });
  channel.deliver({ buildError: null });
  channel.deliver({
    timer: { running: true, elapsedMs: 1_000, atMs: 1_000 },
    nowMs: 1_000
  });

  expect(reload).not.toHaveBeenCalled();
  expect(error).not.toHaveBeenCalled();
});

it("remote controller keeps the sync channel open after ended so it can re-handshake", async () => {
  const { root, channel } = await mountRemoteForTest(
    manifestWithSlides([{ key: "intro" }, { key: "end" }])
  );

  channel.deliver({ close: true });
  button(root, "next").click();
  button(root, "prev").click();

  expect(channel.closed).toBe(false);
  expect(channel.sent).toEqual([]);
});

it("pace math uses section piecewise timing", () => {
  const manifest = manifestWithSlides(
    [{ key: "a" }, { key: "b" }, { key: "c" }, { key: "d" }],
    {
      plannedDurationMs: 60_000,
      sections: [
        { name: "One", startIndex: 0, endIndex: 1, plannedDurationMs: 20_000 },
        { name: "Two", startIndex: 2, endIndex: 3, plannedDurationMs: 40_000 }
      ]
    }
  );

  expect(expectedElapsedAtSlide(manifest, 0)).toBe(0);
  expect(expectedElapsedAtSlide(manifest, 1)).toBe(10_000);
  expect(expectedElapsedAtSlide(manifest, 2)).toBe(20_000);
  expect(expectedElapsedAtSlide(manifest, 3)).toBe(40_000);
  expect(expectedElapsedAtSlide(manifest, 4)).toBe(60_000);
});

it("pace math falls back to whole-deck timing without sections", () => {
  const manifest = manifestWithSlides([{ key: "a" }, { key: "b" }, { key: "c" }], {
    plannedDurationMs: 60_000
  });

  expect(expectedElapsedAtSlide(manifest, 0)).toBe(0);
  expect(expectedElapsedAtSlide(manifest, 1)).toBe(20_000);
  expect(expectedElapsedAtSlide(manifest, 2)).toBe(40_000);
  expect(expectedElapsedAtSlide(manifest, 3)).toBe(60_000);
});

it("pace math excludes skipped slides from whole-deck timing", () => {
  const manifest = manifestWithSlides(
    [
      { key: "a" },
      { key: "skip", skip: true },
      { key: "b" },
      { key: "c" },
      { key: "appendix", skip: true }
    ],
    { plannedDurationMs: 60_000 }
  );

  expect(Array.from({ length: 6 }, (_, index) => expectedElapsedAtSlide(manifest, index))).toEqual([
    0, 20_000, 20_000, 40_000, 60_000, 60_000
  ]);
});

it("pace math stays finite inside an all-skipped deck", () => {
  const manifest = manifestWithSlides(
    [{ key: "a", skip: true }, { key: "b", skip: true }],
    { plannedDurationMs: 60_000 }
  );

  expect(expectedElapsedAtSlide(manifest, 1)).toBe(0);
  expect(expectedElapsedAtSlide(manifest, 2)).toBe(60_000);
});

it("pace math and labels exclude skipped slides within sections", () => {
  const manifest = manifestWithSlides(
    [
      { key: "a" },
      { key: "skip-one", skip: true },
      { key: "b" },
      { key: "c" },
      { key: "skip-two", skip: true },
      { key: "d" },
      { key: "appendix", skip: true }
    ],
    {
      plannedDurationMs: 60_000,
      sections: [
        { name: "One", startIndex: 0, endIndex: 2, plannedDurationMs: 20_000 },
        { name: "Two", startIndex: 3, endIndex: 6, plannedDurationMs: 40_000 }
      ]
    }
  );

  expect(Array.from({ length: 8 }, (_, index) => expectedElapsedAtSlide(manifest, index))).toEqual([
    0, 10_000, 10_000, 20_000, 40_000, 40_000, 60_000, 60_000
  ]);
  expect(remotePaceState(manifest, 2, 5_000, true)).toEqual({ kind: "ahead", label: "0:05 ahead" });
  expect(remotePaceState(manifest, 2, 15_000, true)).toEqual({ kind: "onpace", label: "on pace" });
  expect(remotePaceState(manifest, 2, 25_000, true)).toEqual({ kind: "behind", label: "0:05 behind" });
  expect(remotePaceState(manifest, 1, 9_000, true)).toEqual({ kind: "ahead", label: "0:01 ahead" });
  expect(remotePaceState(manifest, 1, 10_000, true)).toEqual({ kind: "onpace", label: "on pace" });
  expect(remotePaceState(manifest, 1, 11_000, true)).toEqual({ kind: "behind", label: "0:01 behind" });
});

it("pace math holds inside a skipped section and consumes its time at the next section", () => {
  const manifest = manifestWithSlides(
    [
      { key: "a" },
      { key: "skip-one", skip: true },
      { key: "skip-two", skip: true },
      { key: "b" },
      { key: "c" }
    ],
    {
      plannedDurationMs: 60_000,
      sections: [
        { name: "Intro", startIndex: 0, endIndex: 0, plannedDurationMs: 10_000 },
        { name: "Backup", startIndex: 1, endIndex: 2, plannedDurationMs: 20_000 },
        { name: "End", startIndex: 3, endIndex: 4, plannedDurationMs: 30_000 }
      ]
    }
  );

  expect(Array.from({ length: 6 }, (_, index) => expectedElapsedAtSlide(manifest, index))).toEqual([
    0, 10_000, 10_000, 30_000, 45_000, 60_000
  ]);
});

it("pace state selection covers ahead on-pace behind overrun paused and null planned time", () => {
  const manifest = manifestWithSlides([{ key: "a" }, { key: "b" }, { key: "c" }], {
    plannedDurationMs: 60_000
  });
  const unplanned = manifestWithSlides([{ key: "a" }, { key: "b" }, { key: "c" }]);

  expect(remotePaceState(manifest, 1, 15_000, true)).toEqual({
    kind: "ahead",
    label: "0:05 ahead"
  });
  expect(remotePaceState(manifest, 1, 20_000, true)).toEqual({
    kind: "onpace",
    label: "on pace"
  });
  expect(remotePaceState(manifest, 1, 25_000, true)).toEqual({
    kind: "onpace",
    label: "on pace"
  });
  expect(remotePaceState(manifest, 1, 45_000, true)).toEqual({
    kind: "behind",
    label: "0:05 behind"
  });
  expect(remotePaceState(manifest, 1, 70_000, true)).toEqual({
    kind: "overrun",
    label: "+0:10 over"
  });
  expect(remotePaceState(manifest, 1, 15_000, false)).toEqual({
    kind: "paused",
    label: "Paused"
  });
  expect(remotePaceState(unplanned, 1, 15_000, true)).toBeNull();
});

it("pace state selection uses uneven-section slide windows", () => {
  const manifest = manifestWithSlides(
    [
      { key: "s1" },
      { key: "s2" },
      { key: "s3" },
      { key: "s4" },
      { key: "s5" },
      { key: "s6" },
      { key: "s7" },
      { key: "s8" },
      { key: "s9" },
      { key: "s10" }
    ],
    {
      plannedDurationMs: 30 * 60_000,
      sections: [
        { name: "Fast", startIndex: 0, endIndex: 4, plannedDurationMs: 5 * 60_000 },
        { name: "Deep", startIndex: 5, endIndex: 9, plannedDurationMs: 25 * 60_000 }
      ]
    }
  );

  expect(remotePaceState(manifest, 5, 4 * 60_000, true)).toEqual({
    kind: "ahead",
    label: "1:00 ahead"
  });
  expect(remotePaceState(manifest, 5, 8 * 60_000, true)).toEqual({
    kind: "onpace",
    label: "on pace"
  });
  expect(remotePaceState(manifest, 5, 12 * 60_000, true)).toEqual({
    kind: "behind",
    label: "2:00 behind"
  });
});

it("remote manifest fetch failure is visible", async () => {
  const root = document.createElement("main");
  document.body.appendChild(root);

  const view = await mountRemoteView({
    root,
    manifestUrl: "manifest.json",
    fetcher: vi.fn(async () => fail(500)) as typeof fetch,
    channelFactory: () => mockChannel(),
    window,
    document,
    bus: window
  });
  views.push(view);

  expect(root.textContent).toContain("Failed to load manifest.json: 500");
  expect(root.className).toContain("peitho-remote-error");
});

function chaseRow(root: HTMLElement): HTMLElement {
  const el = root.querySelector<HTMLElement>('[data-peitho-remote="chase"]');
  if (el == null) throw new Error("missing chase row");
  vi.spyOn(el, "getBoundingClientRect").mockReturnValue({
    left: 100,
    right: 300,
    width: 200,
    top: 0,
    bottom: 34,
    height: 34,
    x: 100,
    y: 0,
    toJSON: () => ({})
  } as DOMRect);
  return el;
}

function scrubEvent(type: string, clientX: number, pointerId = 1): PointerEvent {
  const event = new MouseEvent(type, {
    bubbles: true,
    cancelable: true,
    button: 0,
    clientX
  }) as PointerEvent;
  Object.defineProperty(event, "pointerId", { configurable: true, value: pointerId });
  return event;
}

function text(root: HTMLElement, key: string): string | null | undefined {
  return root.querySelector<HTMLElement>(`[data-peitho-remote="${key}"]`)?.textContent;
}

const scrubDeck = (): Manifest =>
  manifestWithSlides([
    { key: "a", title: "Alpha" },
    { key: "b", title: "Bravo", skip: true },
    { key: "c", title: "Charlie" },
    { key: "d", title: "Delta" },
    { key: "e", title: "Echo", revealSteps: 2 }
  ]);

it("remote chase scrub previews locally and posts only on release", async () => {
  const previewNavigations: unknown[] = [];
  const { root, channel } = await mountRemoteForTest(scrubDeck(), mockChannel(), {
    mountPresentShell: mockMountPresentShell(previewNavigations)
  });
  const chase = chaseRow(root);

  // 4 presented slides (a, c, d, e) across 200px: ratio 0.5 rounds to the third (d).
  chase.dispatchEvent(scrubEvent("pointerdown", 200));
  expect(text(root, "title")).toBe("Delta");
  expect(text(root, "counter")).toBe("4 / 5");
  expect(previewNavigations.at(-1)).toEqual({ to: { index: 3, step: 0 } });
  expect(root.querySelector<HTMLElement>(".peitho-remote")?.dataset.peithoScrubbing).toBe("true");

  chase.dispatchEvent(scrubEvent("pointermove", 300));
  expect(text(root, "title")).toBe("Echo");
  expect(channel.sent).toEqual([]);

  chase.dispatchEvent(scrubEvent("pointerup", 300));
  expect(channel.sent).toEqual([{ index: 4, step: 0 }]);
  expect(text(root, "counter")).toBe("5 / 5");
  expect(root.querySelector<HTMLElement>(".peitho-remote")?.dataset.peithoScrubbing).toBe("false");
});

it("remote chase scrub never lands on a skipped slide", async () => {
  const { root, channel } = await mountRemoteForTest(scrubDeck());
  const chase = chaseRow(root);

  // ratio 0.3 → presented position 1 → slide c (index 2), never the skipped b.
  chase.dispatchEvent(scrubEvent("pointerdown", 160));
  chase.dispatchEvent(scrubEvent("pointerup", 160));

  expect(channel.sent).toEqual([{ index: 2, step: 0 }]);
});

it("remote chase scrub cancel restores the current slide and posts nothing", async () => {
  const previewNavigations: unknown[] = [];
  const { root, channel } = await mountRemoteForTest(scrubDeck(), mockChannel(), {
    mountPresentShell: mockMountPresentShell(previewNavigations)
  });
  const chase = chaseRow(root);

  chase.dispatchEvent(scrubEvent("pointerdown", 300));
  chase.dispatchEvent(scrubEvent("pointercancel", 300));

  expect(channel.sent).toEqual([]);
  expect(text(root, "title")).toBe("Alpha");
  expect(previewNavigations.at(-1)).toEqual({ to: { index: 0, step: 0 } });
});

it("remote chase scrub released on the current slide keeps its reveal step", async () => {
  const { root, channel } = await mountRemoteForTest(scrubDeck());
  channel.deliver({ index: 4, step: 1 });
  const chase = chaseRow(root);

  chase.dispatchEvent(scrubEvent("pointerdown", 200));
  chase.dispatchEvent(scrubEvent("pointermove", 299));
  chase.dispatchEvent(scrubEvent("pointerup", 299));

  expect(channel.sent).toEqual([]);
  expect(text(root, "counter")).toBe("5 / 5");
});

it("remote chase scrub ignores other pointers while one finger drags", async () => {
  const { root, channel } = await mountRemoteForTest(scrubDeck());
  const chase = chaseRow(root);

  chase.dispatchEvent(scrubEvent("pointerdown", 300, 1));
  chase.dispatchEvent(scrubEvent("pointerdown", 100, 2));
  chase.dispatchEvent(scrubEvent("pointerup", 100, 2));
  expect(channel.sent).toEqual([]);
  chase.dispatchEvent(scrubEvent("pointerup", 300, 1));

  expect(channel.sent).toEqual([{ index: 4, step: 0 }]);
});

it("remote chase scrub is inert before sync and after the session ends", async () => {
  const { root, channel } = await mountRemoteForTest(scrubDeck(), mockChannel(), {
    autoSync: false
  });
  const chase = chaseRow(root);

  chase.dispatchEvent(scrubEvent("pointerdown", 300));
  expect(text(root, "title")).toBe("Alpha");
  chase.dispatchEvent(scrubEvent("pointerup", 300));
  expect(channel.sent).toEqual([]);

  channel.deliver({ synced: true });
  channel.deliver({ close: true });
  chase.dispatchEvent(scrubEvent("pointerdown", 300));
  chase.dispatchEvent(scrubEvent("pointerup", 300));
  expect(channel.sent).toEqual([]);
  expect(text(root, "title")).toBe("Alpha");
});
