import { useEffect, type ReactNode } from "react";
import { Button } from "@tablr/ui/components/button";
import { X } from "lucide-react";
import type { Words } from "./i18n";

/** A panel over the day: from the bottom on a phone, centred on a tablet. */
export function Sheet({
  title,
  w,
  onClose,
  children,
}: {
  title: string;
  w: Words;
  onClose: () => void;
  children: ReactNode;
}) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, [onClose]);
  return (
    <div
      className="fixed inset-0 z-20 flex items-end justify-center bg-black/30 sm:items-center"
      onClick={onClose}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className="max-h-[90vh] w-full max-w-lg overflow-y-auto rounded-t-2xl bg-background p-6 shadow-lg sm:rounded-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="mb-4 flex items-start justify-between gap-4">
          <h2 className="text-lg font-semibold">{title}</h2>
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label={w.close}
            onClick={onClose}
          >
            <X />
          </Button>
        </div>
        {children}
      </div>
    </div>
  );
}
