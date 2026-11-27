import type { ButtonHTMLAttributes } from "react";

interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  icon: string;
}

/** A button with an image icon, and optionally a label after it. */
export default function IconButton({ icon, className, children, ...props }: IconButtonProps) {
  return (
    <button {...props} className={`icon_button ${className ?? ""}`}>
      <img src={icon} alt="" />
      {children}
    </button>
  );
}
