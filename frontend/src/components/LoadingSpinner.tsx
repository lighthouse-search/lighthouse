import type { CSSProperties } from "react";

interface LoadingSpinnerProps {
  size?: number;
  speed?: string;
  style?: CSSProperties;
}

export default function LoadingSpinner({ size = 20, speed = "1s", style }: LoadingSpinnerProps) {
  const borderPixels = size / 4;

  return (
    <div
      className="loader"
      style={{
        ...style,
        width: size,
        height: size,
        border: `${borderPixels}px solid #808080`,
        borderTop: `${borderPixels}px solid #ffffff`,
        animation: `spin ${speed} linear infinite`,
      }}
    />
  );
}
