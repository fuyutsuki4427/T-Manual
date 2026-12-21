import { computed, onBeforeUnmount, onMounted, ref, type Ref } from 'vue';

export interface ThreeColumnLayoutOptions {
  storageKey: string;
  defaultLeft: number;
  defaultRight: number;
  minLeft: number;
  maxLeft: number;
  minRight: number;
  maxRight: number;
  minCenter: number;
  splitterTotal?: number;
  narrowMinLeft?: number;
  narrowMinRight?: number;
}

function clamp(val: number, min: number, max: number): number {
  return Math.min(Math.max(val, min), max);
}

export function useThreeColumnLayout(
  containerRef: Ref<HTMLElement | null>,
  options: ThreeColumnLayoutOptions
) {
  const {
    storageKey,
    defaultLeft,
    defaultRight,
    minLeft,
    maxLeft,
    minRight,
    maxRight,
    minCenter,
    splitterTotal = 12,
    narrowMinLeft = 180,
    narrowMinRight = 200,
  } = options;

  function loadWidths(): { left: number; right: number } {
    try {
      const raw = window.localStorage.getItem(storageKey);
      if (!raw) return { left: defaultLeft, right: defaultRight };
      const parsed = JSON.parse(raw) as { left?: unknown; right?: unknown };
      return {
        left:
          typeof parsed.left === 'number' && Number.isFinite(parsed.left)
            ? clamp(Math.round(parsed.left), minLeft, maxLeft)
            : defaultLeft,
        right:
          typeof parsed.right === 'number' && Number.isFinite(parsed.right)
            ? clamp(Math.round(parsed.right), minRight, maxRight)
            : defaultRight,
      };
    } catch {
      return { left: defaultLeft, right: defaultRight };
    }
  }

  function saveWidths(left: number, right: number) {
    try {
      window.localStorage.setItem(storageKey, JSON.stringify({ left, right }));
    } catch {
      // Ignore storage quota or restricted context errors
    }
  }

  const initial = loadWidths();
  const preferredLeft = ref(initial.left);
  const preferredRight = ref(initial.right);
  const containerWidth = ref(typeof window !== 'undefined' ? window.innerWidth : 1360);
  const resizingSide = ref<'left' | 'right' | null>(null);

  const paneWidths = computed(() => {
    const total = containerWidth.value;
    let left = clamp(preferredLeft.value, minLeft, maxLeft);
    let right = clamp(preferredRight.value, minRight, maxRight);
    if (total <= 0) return { left, right };

    const maxSide = Math.max(0, total - minCenter - splitterTotal);
    if (left + right > maxSide) {
      const minBoth = minLeft + minRight;
      if (maxSide >= minBoth) {
        const excess = left + right - maxSide;
        const leftSlack = Math.max(0, left - minLeft);
        const rightSlack = Math.max(0, right - minRight);
        const totalSlack = leftSlack + rightSlack;
        if (totalSlack > 0) {
          left = Math.round(left - (excess * leftSlack) / totalSlack);
          right = Math.round(right - (excess * rightSlack) / totalSlack);
        }
        left = clamp(left, minLeft, maxLeft);
        right = clamp(right, minRight, maxRight);
        const remainder = left + right - maxSide;
        if (remainder > 0) {
          const trimRight = Math.min(remainder, right - minRight);
          right -= trimRight;
          left -= Math.min(remainder - trimRight, left - minLeft);
        }
      } else {
        const ratio = left / Math.max(1, left + right);
        left = Math.max(narrowMinLeft, Math.floor(maxSide * ratio));
        right = Math.max(narrowMinRight, maxSide - left);
      }
    }
    return { left, right };
  });

  let resizeStartX = 0;
  let resizeStartWidth = 0;
  let resizeOtherWidth = 0;
  let resizeInitPrefLeft = defaultLeft;
  let resizeInitPrefRight = defaultRight;
  let resizeObserver: ResizeObserver | null = null;

  function stopResize(persist: boolean) {
    if (resizingSide.value === null) return;
    resizingSide.value = null;
    document.body.classList.remove('select-none', 'cursor-col-resize');
    window.removeEventListener('pointermove', onResizeMove);
    window.removeEventListener('pointerup', onResizeUp);
    window.removeEventListener('pointercancel', onResizeUp);
    window.removeEventListener('keydown', onResizeKeyDown);
    if (persist) saveWidths(preferredLeft.value, preferredRight.value);
  }

  function onResizeMove(e: PointerEvent) {
    const side = resizingSide.value;
    if (!side) return;
    e.preventDefault();
    const total = containerRef.value?.clientWidth || containerWidth.value;
    const dx = e.clientX - resizeStartX;
    if (side === 'left') {
      const maxL = Math.max(minLeft, Math.min(maxLeft, total - resizeOtherWidth - minCenter - splitterTotal));
      preferredLeft.value = Math.round(clamp(resizeStartWidth + dx, minLeft, maxL));
    } else {
      const maxR = Math.max(minRight, Math.min(maxRight, total - resizeOtherWidth - minCenter - splitterTotal));
      preferredRight.value = Math.round(clamp(resizeStartWidth - dx, minRight, maxR));
    }
  }

  function onResizeUp() {
    stopResize(true);
  }

  function onResizeKeyDown(e: KeyboardEvent) {
    if (e.key === 'Escape' && resizingSide.value !== null) {
      e.preventDefault();
      preferredLeft.value = resizeInitPrefLeft;
      preferredRight.value = resizeInitPrefRight;
      stopResize(false);
    }
  }

  function startResize(side: 'left' | 'right', e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    stopResize(false);
    const cur = paneWidths.value;
    resizeInitPrefLeft = preferredLeft.value;
    resizeInitPrefRight = preferredRight.value;
    preferredLeft.value = cur.left;
    preferredRight.value = cur.right;
    resizingSide.value = side;
    resizeStartX = e.clientX;
    resizeStartWidth = side === 'left' ? cur.left : cur.right;
    resizeOtherWidth = side === 'left' ? cur.right : cur.left;
    document.body.classList.add('select-none', 'cursor-col-resize');
    window.addEventListener('pointermove', onResizeMove, { passive: false });
    window.addEventListener('pointerup', onResizeUp);
    window.addEventListener('pointercancel', onResizeUp);
    window.addEventListener('keydown', onResizeKeyDown);
  }

  function resetPane(side: 'left' | 'right') {
    if (side === 'left') preferredLeft.value = defaultLeft;
    else preferredRight.value = defaultRight;
    saveWidths(preferredLeft.value, preferredRight.value);
  }

  function onSplitterKeyDown(side: 'left' | 'right', e: KeyboardEvent) {
    if (e.key === 'Home') {
      e.preventDefault();
      resetPane(side);
      return;
    }
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    e.preventDefault();
    const step = e.shiftKey ? 40 : 16;
    const dir = e.key === 'ArrowRight' ? 1 : -1;
    const total = containerRef.value?.clientWidth || containerWidth.value;
    const cur = paneWidths.value;
    if (side === 'left') {
      const maxL = Math.max(minLeft, Math.min(maxLeft, total - cur.right - minCenter - splitterTotal));
      preferredLeft.value = Math.round(clamp(cur.left + dir * step, minLeft, maxL));
    } else {
      const maxR = Math.max(minRight, Math.min(maxRight, total - cur.left - minCenter - splitterTotal));
      preferredRight.value = Math.round(clamp(cur.right - dir * step, minRight, maxR));
    }
    saveWidths(preferredLeft.value, preferredRight.value);
  }

  function syncContainerWidth() {
    containerWidth.value = containerRef.value?.clientWidth || window.innerWidth;
  }

  function observeContainer() {
    resizeObserver?.disconnect();
    resizeObserver = null;
    syncContainerWidth();
    if (typeof ResizeObserver !== 'undefined' && containerRef.value) {
      resizeObserver = new ResizeObserver(() => syncContainerWidth());
      resizeObserver.observe(containerRef.value);
    }
  }

  onMounted(() => {
    observeContainer();
    window.addEventListener('resize', syncContainerWidth);
  });

  onBeforeUnmount(() => {
    stopResize(false);
    resizeObserver?.disconnect();
    resizeObserver = null;
    window.removeEventListener('resize', syncContainerWidth);
  });

  return {
    paneWidths,
    resizingSide,
    startResize,
    stopResize,
    resetPane,
    onSplitterKeyDown,
    syncContainerWidth,
    observeContainer,
  };
}
