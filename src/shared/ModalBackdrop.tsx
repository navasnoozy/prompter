import { useEffect, useEffectEvent, useRef, type ReactNode } from "react";
import { useFocusReturn } from "./useFocusReturn";

const FOCUSABLE_SELECTOR =
  'a[href], button:not([disabled]), textarea, input, select, [tabindex]:not([tabindex="-1"])';

type ModalBackdropProps = {
  children: ReactNode;
  /** The user pressed Escape. */
  onClose: () => void;
};

/**
 * Input methods for Japanese, Chinese and other languages use Escape to leave
 * the text that is being composed. WebKit sends that key after it has ended the
 * composition, so only the key code 229 still tells.
 */
function belongsToInputMethod(event: KeyboardEvent): boolean {
  return event.isComposing || event.keyCode === 229;
}

export function ModalBackdrop({ children, onClose }: ModalBackdropProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const handleEscape = useEffectEvent(onClose);
  useFocusReturn();

  useEffect(() => {
    const container = containerRef.current;

    const focusableElements = () =>
      Array.from(
        container?.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR) ?? [],
      ).filter((element) => !element.closest("[hidden]"));

    // React applies autoFocus before effects run; only move focus into the
    // dialog when nothing inside it holds focus yet.
    if (container && !container.contains(document.activeElement)) {
      focusableElements()[0]?.focus();
    }

    const handleKeydown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        // A held key must not answer the question that its first press raised.
        if (!event.repeat && !belongsToInputMethod(event)) handleEscape();
        return;
      }
      if (event.key !== "Tab") return;

      const elements = focusableElements();
      if (elements.length === 0) return;

      const first = elements[0];
      const last = elements[elements.length - 1];
      const active = document.activeElement;
      const activeInside =
        active instanceof HTMLElement && container?.contains(active);

      if (event.shiftKey) {
        if (!activeInside || active === first) {
          event.preventDefault();
          last.focus();
        }
      } else if (!activeInside || active === last) {
        event.preventDefault();
        first.focus();
      }
    };

    window.addEventListener("keydown", handleKeydown);
    return () => window.removeEventListener("keydown", handleKeydown);
  }, []);

  return (
    <div className="modal-backdrop" ref={containerRef} role="presentation">
      {children}
    </div>
  );
}
