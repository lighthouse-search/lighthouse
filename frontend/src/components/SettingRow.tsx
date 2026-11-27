import type { ReactNode } from "react";

interface SettingRowProps {
  header: string;
  description: string;
  /** The control, e.g. a <select>. */
  children: ReactNode;
}

/** A setting: its control and name on one line, with a description underneath. */
export default function SettingRow({ header, description, children }: SettingRowProps) {
  return (
    <div className="setting_row">
      <div className="setting_row_topbar">
        {children}
        <p className="setting_row_header">{header}</p>
      </div>
      <p className="setting_row_description greyText">{description}</p>
    </div>
  );
}
