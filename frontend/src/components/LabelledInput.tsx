import type { InputHTMLAttributes, ReactNode } from "react";

interface LabelledInputProps extends InputHTMLAttributes<HTMLInputElement> {
  header: string;
  /** Shown instead of the input, e.g. a read-only value with a "Change" link. */
  children?: ReactNode;
}

/** An input (or other content) with a small label above it. */
export default function LabelledInput({ header, children, className, ...props }: LabelledInputProps) {
  return (
    <label className={`labelled_input ${className ?? ""}`}>
      <p className="labelled_input_header">{header}</p>
      <div className="labelled_input_content">
        {children ?? <input {...props} className="labelled_input_input" />}
      </div>
    </label>
  );
}
