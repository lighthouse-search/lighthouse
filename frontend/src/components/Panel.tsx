import type { ReactNode } from "react";

interface PanelProps {
  header?: string;
  description?: string;
  className?: string;
  children?: ReactNode;
}

/** An outlined section with a heading, as on the settings page. */
export default function Panel({ header, description, className, children }: PanelProps) {
  return (
    <div className={`panel outline ${className ?? ""}`}>
      <div className="panel_topbar">
        {header && <p className="panel_header">{header}</p>}
        {description && <p className="panel_description greyText">{description}</p>}
      </div>
      {children}
    </div>
  );
}
