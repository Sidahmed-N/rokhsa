import { useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";

import { currentLanguage } from "@/i18n";

const GAP = 4;
const EDGE = 8;

/**
 * A small panel under a field: the calendar, the hours.
 *
 * Drawn at the end of the page, not inside the field, because a dialog's
 * scrolling body would cut it off. Escape closes it alone, not the dialog.
 */
export default function Popup({
  anchor,
  onClose,
  children,
  label,
}: {
  anchor: RefObject<HTMLElement | null>;
  onClose: () => void;
  children: ReactNode;
  label: string;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);

  useLayoutEffect(() => {
    const field = anchor.current?.getBoundingClientRect();
    const box = panel.current?.getBoundingClientRect();
    if (!field || !box) return;
    const wanted = currentLanguage() === "ar" ? field.right - box.width : field.left;
    const x = Math.max(EDGE, Math.min(wanted, window.innerWidth - box.width - EDGE));
    const below = field.bottom + GAP;
    const fits = below + box.height <= window.innerHeight - EDGE;
    const y = fits ? below : Math.max(EDGE, field.top - GAP - box.height);
    setAt({ x, y });
  }, [anchor]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      onClose();
    };
    const inside = (target: EventTarget | null) =>
      target instanceof Node &&
      (panel.current?.contains(target) || anchor.current?.contains(target));
    const onPointer = (event: PointerEvent) => {
      if (!inside(event.target)) onClose();
    };
    // The field moved away from under the panel.
    const onScroll = (event: Event) => {
      if (!(event.target instanceof Node && panel.current?.contains(event.target))) onClose();
    };
    // Capture, so it is heard before the dialog's own Escape.
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("pointerdown", onPointer, true);
    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", onClose);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("pointerdown", onPointer, true);
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", onClose);
    };
  }, [anchor, onClose]);

  return createPortal(
    <div
      ref={panel}
      role="dialog"
      aria-label={label}
      className="fixed z-[60] rounded-lg border border-line bg-surface p-3 shadow-overlay"
      // Measured on the screen, so not a logical position.
      style={{ left: at?.x ?? 0, top: at?.y ?? 0, visibility: at ? "visible" : "hidden" }}
    >
      {children}
    </div>,
    document.body,
  );
}
