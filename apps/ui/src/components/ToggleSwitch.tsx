interface ToggleSwitchProps {
  checked: boolean;
  onChange: (next: boolean) => void;
  ariaLabel?: string;
}

export function ToggleSwitch({
  checked,
  onChange,
  ariaLabel,
}: ToggleSwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      onClick={(e) => {
        e.stopPropagation();
        onChange(!checked);
      }}
      className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full p-[0.1875rem] transition-colors duration-150 focus:outline-none ${
        checked ? "bg-accent" : "bg-[#3f424c] hover:bg-[#4b4f5b]"
      }`}
    >
      <span
        className={`block h-3.5 w-3.5 rounded-full bg-white transition-transform duration-150 ease-out ${
          checked ? "translate-x-4" : "translate-x-0"
        }`}
      />
    </button>
  );
}
