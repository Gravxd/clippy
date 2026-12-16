import { useId } from "react";

interface ClippyLogoProps {
  size?: number;
  className?: string;
}

/**
 * Clippy brand mark (Bold C Monogram): luminous violet squircle with a solid
 * white "C" arc framing a cleanly nested emerald play mark.
 */
export function ClippyLogo({ size = 36, className = "" }: ClippyLogoProps) {
  const uid = useId().replace(/:/g, "");
  const gradBg = `clippy-bg-${uid}`;
  const gradRim = `clippy-rim-${uid}`;

  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 128 128"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      className={className}
    >
      <defs>
        <linearGradient
          id={gradBg}
          x1="12"
          y1="8"
          x2="116"
          y2="120"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0%" stopColor="#9B7BFF" />
          <stop offset="55%" stopColor="#7C5CFF" />
          <stop offset="100%" stopColor="#4A2CE0" />
        </linearGradient>
        <linearGradient
          id={gradRim}
          x1="64"
          y1="6"
          x2="64"
          y2="122"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0%" stopColor="white" stopOpacity="0.34" />
          <stop offset="50%" stopColor="white" stopOpacity="0.06" />
          <stop offset="100%" stopColor="black" stopOpacity="0.2" />
        </linearGradient>
      </defs>

      <rect x="6" y="6" width="116" height="116" rx="28" fill={`url(#${gradBg})`} />
      <rect
        x="7.5"
        y="7.5"
        width="113"
        height="113"
        rx="26.5"
        stroke={`url(#${gradRim})`}
        strokeWidth="3"
      />

      {/* Bold white "C" ring (open cleanly to the right) */}
      <path
        d="M84 41.5A30 30 0 1 0 84 86.5"
        stroke="white"
        strokeWidth="13"
        strokeLinecap="round"
      />

      {/* Emerald play triangle neatly nestled inside the C */}
      <path
        d="M58 51.8C58 49.6 60.4 48.3 62.3 49.4L79.5 59.6C81.3 60.7 81.3 63.3 79.5 64.4L62.3 74.6C60.4 75.7 58 74.4 58 72.2V51.8Z"
        fill="#34D399"
      />
    </svg>
  );
}
