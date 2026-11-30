import type { InputHTMLAttributes, ReactNode } from "react";
import { X } from "lucide-react";

interface Props extends Omit<InputHTMLAttributes<HTMLInputElement>, "value"> {
  value: string | number;
  onClear?: () => void;
  leftIcon?: ReactNode;
  containerClassName?: string;
}

/** Input wrapper that displays an inline `×` clear button whenever text is present. */
export function ClearableInput({
  value,
  onClear,
  leftIcon,
  containerClassName = "relative",
  className = "",
  disabled,
  ...rest
}: Props) {
  const hasValue = String(value ?? "").length > 0;
  const showClear = Boolean(onClear) && hasValue && !disabled;

  return (
    <div className={containerClassName}>
      {leftIcon}
      <input
        value={value}
        disabled={disabled}
        className={`${className} ${showClear ? "pr-7" : ""}`}
        {...rest}
      />
      {showClear && (
        <button
          type="button"
          onMouseDown={(e) => e.preventDefault()}
          onClick={(e) => {
            e.preventDefault();
            e.stopPropagation();
            onClear?.();
          }}
          aria-label="Clear input"
          title="Clear"
          className="absolute right-1.5 top-1/2 -translate-y-1/2 rounded p-0.5 text-zinc-500 transition hover:bg-zinc-800 hover:text-zinc-200 cursor-pointer"
        >
          <X className="h-3.5 w-3.5" />
        </button>
      )}
    </div>
  );
}
