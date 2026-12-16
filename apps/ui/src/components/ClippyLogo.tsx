interface ClippyLogoProps {
  size?: number;
  className?: string;
}

/**
 * Clippy brand mark: a luminous violet squircle framing a stylized
 * camera-clip viewfinder bracket + crisp rounded play cut.
 */
export function ClippyLogo({ size = 36, className = "" }: ClippyLogoProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 256 256"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      className={className}
    >
      <defs>
        <linearGradient
          id="clippy-squircle"
          x1="24"
          y1="16"
          x2="232"
          y2="244"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0%" stopColor="#9B7BFF" />
          <stop offset="48%" stopColor="#6E4AFF" />
          <stop offset="100%" stopColor="#3B1FD1" />
        </linearGradient>
        <linearGradient
          id="clippy-rim"
          x1="128"
          y1="8"
          x2="128"
          y2="248"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0%" stopColor="white" stopOpacity="0.35" />
          <stop offset="45%" stopColor="white" stopOpacity="0.06" />
          <stop offset="100%" stopColor="black" stopOpacity="0.2" />
        </linearGradient>
        <linearGradient
          id="clippy-glyph"
          x1="88"
          y1="72"
          x2="188"
          y2="184"
          gradientUnits="userSpaceOnUse"
        >
          <stop offset="0%" stopColor="#FFFFFF" />
          <stop offset="100%" stopColor="#E4DCFF" />
        </linearGradient>
      </defs>

      {/* Outer squircle */}
      <rect
        x="8"
        y="8"
        width="240"
        height="240"
        rx="60"
        fill="url(#clippy-squircle)"
      />
      {/* Subtle glass rim highlight */}
      <rect
        x="11"
        y="11"
        width="234"
        height="234"
        rx="57"
        stroke="url(#clippy-rim)"
        strokeWidth="6"
      />

      {/* Stylized "C" viewfinder clip frame */}
      <path
        d="M174 74H106C88.3269 74 74 88.3269 74 106V150C74 167.673 88.3269 182 106 182H174"
        stroke="white"
        strokeOpacity="0.28"
        strokeWidth="18"
        strokeLinecap="round"
      />

      {/* Crisp rounded play / clip spark */}
      <path
        d="M106 89.5C106 83.2 112.9 79.3 118.3 82.5L183.5 121C188.8 124.1 188.8 131.9 183.5 135L118.3 173.5C112.9 176.7 106 172.8 106 166.5V89.5Z"
        fill="url(#clippy-glyph)"
      />

      {/* Subtle bright live-clip accent pip tucked cleanly on top-right corner */}
      <circle cx="192" cy="64" r="14" fill="#34D399" />
      <circle
        cx="192"
        cy="64"
        r="14"
        stroke="#2B149C"
        strokeOpacity="0.35"
        strokeWidth="4"
      />
    </svg>
  );
}
