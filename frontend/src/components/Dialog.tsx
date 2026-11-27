"use client";

import type { ReactNode } from "react";

interface DialogProps {
  id: string;
  header: string;
  className?: string;
  children?: ReactNode;
}

/** A native <dialog> with a header and close button. Open it with `showModal()` on the element with `id`. */
export default function Dialog({ id, header, className, children }: DialogProps) {
  function close() {
    (document.getElementById(id) as HTMLDialogElement | null)?.close();
  }

  return (
    <dialog className={`dialog_element ${className ?? ""}`} id={id}>
      <div className="dialog">
        <div className="dialog_top">
          <h1 className="dialog_header">{header}</h1>
          <button onClick={close} className="button dialog_close" aria-label="Close">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
              <path d="M6 6l12 12M18 6L6 18" />
            </svg>
          </button>
        </div>
        {children}
      </div>
    </dialog>
  );
}
