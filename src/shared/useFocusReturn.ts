import { useEffect, useRef } from "react";

/**
 * Gives the focus back to whatever had it before the component appeared, unless
 * the user has moved it somewhere else by then.
 */
export function useFocusReturn(): void {
  // Read while rendering, before React applies a child's autoFocus. An effect
  // would find the dialog's input instead of the button that opened it.
  const previousRef = useRef(document.activeElement);

  useEffect(() => {
    const previous = previousRef.current;
    return () => {
      // A removed element that had the focus leaves it on the body.
      const focusIsFree = document.activeElement === document.body;
      if (focusIsFree && previous instanceof HTMLElement) previous.focus();
    };
  }, []);
}
