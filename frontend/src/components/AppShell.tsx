import type { CSSProperties, ReactNode } from "react";
import Topbar from "@/components/Topbar";

interface AppShellProps {
  children?: ReactNode;
  className?: string;
  style?: CSSProperties;
  /** Put the photo behind the whole page (the search home) rather than just the topbar. */
  fullBackground?: boolean;
}

/** The page frame: the topbar, with the page's content scrolling beneath it. */
export default function AppShell({ children, className, style, fullBackground = false }: AppShellProps) {
  return (
    <div className={`app_shell ${fullBackground ? "photo_background" : ""}`}>
      <Topbar className={fullBackground ? "" : "photo_background"} />
      <div className="app_shell_children">
        <div className={className} style={style}>
          {children}
        </div>
      </div>
    </div>
  );
}
