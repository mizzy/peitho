export function nextNonSkippedIndex(
  slides: ReadonlyArray<{ skip?: boolean }>,
  from: number,
  direction: 1 | -1
): number | null {
  let index = from + direction;
  while (index >= 0 && index < slides.length) {
    if (slides[index].skip !== true) return index;
    index += direction;
  }
  return null;
}

export function initialSlideIndex(slides: ReadonlyArray<{ skip?: boolean }>): number | null {
  if (slides.length === 0) return null;
  return nextNonSkippedIndex(slides, -1, 1) ?? 0;
}

export function presentedBefore(slides: ReadonlyArray<{ skip: boolean }>, index: number): number {
  let count = 0;
  for (let i = 0; i < slides.length && i < index; i += 1) {
    if (slides[i].skip !== true) count += 1;
  }
  return count;
}

export function presentedCount(slides: ReadonlyArray<{ skip: boolean }>): number {
  return slides.reduce((count, slide) => count + (slide.skip ? 0 : 1), 0);
}

export function slideProgress(slides: ReadonlyArray<{ skip: boolean }>, index: number): number {
  const count = presentedCount(slides);
  if (count === 0) return 0;
  if (count === 1) return 1;
  const position = presentedBefore(slides, index) - (slides[index]?.skip === true ? 1 : 0);
  return Math.min(1, Math.max(0, position / (count - 1)));
}

/**
 * Inverse of `slideProgress`: the non-skipped slide whose progress is nearest
 * to `ratio`. Returns null only when every slide is skipped.
 */
export function indexAtProgress(
  slides: ReadonlyArray<{ skip: boolean }>,
  ratio: number
): number | null {
  const count = presentedCount(slides);
  if (count === 0) return null;
  const clamped = Number.isFinite(ratio) ? Math.min(1, Math.max(0, ratio)) : 0;
  let remaining = Math.round(clamped * (count - 1));
  for (let i = 0; i < slides.length; i += 1) {
    if (slides[i].skip) continue;
    if (remaining === 0) return i;
    remaining -= 1;
  }
  return null;
}
