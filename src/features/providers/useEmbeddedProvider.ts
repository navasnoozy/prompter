import {
  useCallback,
  useLayoutEffect,
  useRef,
  type RefObject,
} from "react";
import { useDialogStore } from "../../shared/dialog";
import { publishNotice, publishNoticeIfCurrent } from "../../shared/notices";
import { useLifecycleStore } from "../lifecycle/store";
import { providerGateway } from "./gateway";
import type { PaneInsets } from "./model";
import {
  cancelCurrentPlacement,
  placementErrorMessage,
  registerEnsureProvider,
} from "./placement";
import { useProviderStore } from "./store";

export const MIN_PROVIDER_SIZE = 240;
// Collapses the burst of layout notifications a live window drag produces.
const LAYOUT_COALESCE_MS = 16;

type UseEmbeddedProviderResult = {
  hostRef: RefObject<HTMLDivElement | null>;
};

// Shows the provider's pane over the host element and follows the layout. The
// pane is visible only while the window is presented and no dialog covers it.
// The first request creates it, unless the native side has loaded the page
// already while the interface was starting.
//
// Layout is all this hook reports: the distances of the host element from the
// edges of the page. Where the pane ends up is decided natively, because the
// backend re-derives the pane's frame from them whenever the window itself moves
// or resizes. That split matters because the DOM cannot see a window resize that
// AppKit has already applied, and this hook stops running altogether while the
// window is hidden to the tray.
export function useEmbeddedProvider(): UseEmbeddedProviderResult {
  const provider = useProviderStore((state) => state.provider);
  const mainWindowVisible = useLifecycleStore(
    (state) => state.status?.mainWindowVisible,
  );
  const dialogOpen = useDialogStore((state) => state.dialog !== null);
  const visible = mainWindowVisible === true && !dialogOpen;

  const hostRef = useRef<HTMLDivElement | null>(null);
  // What the user should see by now, as a new object after every change.
  // Declared before the main layout effect so the ref is current by the time it
  // (and its async continuations) read it.
  const wantedRef = useRef({ provider, visible });
  useLayoutEffect(() => {
    wantedRef.current = { provider, visible };
  }, [provider, visible]);

  // Natively, one call can overtake another. So this goes on until nothing has
  // changed during a call, which leaves the last word to the newest one.
  const applyVisibility = useCallback(async () => {
    let wanted;
    do {
      wanted = wantedRef.current;
      await providerGateway.setVisibility(wanted.provider, wanted.visible);
    } while (wanted !== wantedRef.current);
    return wanted;
  }, []);

  const hidePane = useCallback(() => {
    cancelCurrentPlacement();
    useProviderStore.setState({ panelOpen: false });
    applyVisibility().catch((error: unknown) =>
      publishNotice("error", placementErrorMessage(error)),
    );
  }, [applyVisibility]);

  // The pane is no part of the page, so it stays when the interface breaks, and
  // would cover the message about it.
  useLayoutEffect(
    () => () => {
      wantedRef.current = { ...wantedRef.current, visible: false };
      hidePane();
    },
    [hidePane],
  );
  // The last message that a request was refused. A later success takes it back.
  const refusalRef = useRef<number | null>(null);

  const readInsets = useCallback((): PaneInsets | null => {
    const host = hostRef.current;
    if (!host) return null;

    const rect = host.getBoundingClientRect();
    if (rect.width < MIN_PROVIDER_SIZE || rect.height < MIN_PROVIDER_SIZE) {
      return null;
    }

    return {
      left: rect.left,
      top: rect.top,
      right: window.innerWidth - rect.right,
      bottom: window.innerHeight - rect.bottom,
    };
  }, []);

  const ensureProvider = useCallback(async (): Promise<void> => {
    const insets = readInsets();
    if (!insets) throw new Error("The embedded browser area is not ready yet.");

    // The layout goes first, because the pane opens where the last one says.
    await Promise.all([
      providerGateway.resize(provider, insets),
      providerGateway.show(provider),
    ]);
    // Meanwhile, a dialog can have opened or the provider changed.
    const shown = await applyVisibility();
    if (shown.provider !== provider) return;

    useProviderStore.setState({ panelOpen: shown.visible });
    if (refusalRef.current !== null) {
      publishNoticeIfCurrent(refusalRef.current, "info", "Ready");
    }
  }, [applyVisibility, provider, readInsets]);

  useLayoutEffect(() => {
    registerEnsureProvider(ensureProvider);
    return () => registerEnsureProvider(null);
  }, [ensureProvider]);

  useLayoutEffect(() => {
    // Until the state of the window is known, the pane stays as it is: the
    // native side may have opened it already, and a hidden page loads slowly.
    if (mainWindowVisible === undefined) return;
    if (!visible) {
      hidePane();
      return;
    }

    let disposed = false;
    let requested = false;
    let layoutTimer = 0;

    // Asks for the pane as soon as there is room for it, and only reports the
    // layout from then on. If the pane is refused, the next layout asks again.
    const followLayout = async () => {
      const insets = readInsets();
      if (!insets) return;

      const request = requested
        ? providerGateway.resize(provider, insets)
        : ensureProvider();
      requested = true;
      try {
        await request;
      } catch (error) {
        if (disposed) return;
        requested = false;
        refusalRef.current = publishNotice(
          "error",
          placementErrorMessage(error),
        );
      }
    };

    // Deliberately a timer rather than an animation frame: animation frames
    // stop being delivered while the window is occluded, so a pane whose
    // placement depended on them would be left stale by exactly the transitions
    // most likely to move it.
    const layoutChanged = () => {
      window.clearTimeout(layoutTimer);
      layoutTimer = window.setTimeout(
        () => void followLayout(),
        LAYOUT_COALESCE_MS,
      );
    };

    void followLayout();
    const observer = new ResizeObserver(layoutChanged);
    if (hostRef.current) observer.observe(hostRef.current);
    window.addEventListener("resize", layoutChanged);

    return () => {
      disposed = true;
      observer.disconnect();
      window.removeEventListener("resize", layoutChanged);
      window.clearTimeout(layoutTimer);
    };
  }, [
    ensureProvider,
    hidePane,
    mainWindowVisible,
    provider,
    readInsets,
    visible,
  ]);

  return { hostRef };
}
