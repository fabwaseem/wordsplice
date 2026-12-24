// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Button as BaseButton } from "@base-ui/react/button";
import { Checkbox } from "@base-ui/react/checkbox";
import { Dialog } from "@base-ui/react/dialog";
import { Select as BaseSelect } from "@base-ui/react/select";
import { Slider as BaseSlider } from "@base-ui/react/slider";
import { Switch as BaseSwitch } from "@base-ui/react/switch";
import { Tooltip } from "@base-ui/react/tooltip";
import { type ComponentProps, type ReactNode, useId, useRef } from "react";
import { Icon, type IconName } from "./icons";

const cx = (...c: (string | false | undefined)[]) => c.filter(Boolean).join(" ");

type Kind = "steel" | "main" | "quiet" | "danger";
const LOOK: Record<Kind, string> = {
  steel: "bg-steel text-steel-ink hover:bg-steel-2 active:bg-steel-3 data-[popup-open]:bg-steel-2",
  main: "bg-oxide text-tape-ink hover:bg-oxide-2 active:bg-oxide-2",
  quiet: "text-ink hover:bg-bench-2 active:bg-line data-[popup-open]:bg-bench-2",
  danger: "text-grease hover:bg-bench-2 active:bg-line",
};
export const buttonLook = (kind: Kind = "steel", small = false) =>
  cx(
    "inline-flex shrink-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-md font-[560] transition-colors duration-100",
    "disabled:pointer-events-none disabled:opacity-45 data-[disabled]:opacity-45",
    small ? "h-7 px-2.5" : "h-8 px-3",
    LOOK[kind],
  );

type BtnProps = Omit<ComponentProps<"button">, "ref"> & {
  kind?: Kind;
  small?: boolean;
  icon?: IconName;
  busy?: boolean;
};
export function Btn({ kind, small, icon, busy, className, children, disabled, ...p }: BtnProps) {
  return (
    <BaseButton
      {...p}
      disabled={disabled || busy}
      aria-busy={busy || undefined}
      className={cx(buttonLook(kind, small), className)}
    >
      {icon && <Icon name={icon} />}
      {children}
    </BaseButton>
  );
}

/** A name, and the keys that do the same thing. */
export function Tip({ text, keys, children }: { text: string; keys?: string; children: ReactNode }) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger render={children as never} />
      <Tooltip.Portal>
        <Tooltip.Positioner sideOffset={6} className="z-[60]">
          <Tooltip.Popup className="rise flex max-w-72 items-center gap-2 rounded-md bg-ink px-2 py-1 text-sm text-tray shadow-lift">
            {text}
            {keys && <span className="opacity-70">{keys}</span>}
          </Tooltip.Popup>
        </Tooltip.Positioner>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

export function IconBtn({
  icon,
  label,
  keys,
  kind = "quiet",
  small,
  on,
  className,
  ...p
}: BtnProps & { icon: IconName; label: string; keys?: string; on?: boolean }) {
  return (
    <Tip text={label} keys={keys}>
      <BaseButton
        {...p}
        aria-label={label}
        aria-pressed={on}
        className={cx(
          buttonLook(kind, small),
          small ? "w-7" : "w-8",
          "px-0",
          on && "bg-steel text-steel-ink",
          className,
        )}
      >
        <Icon name={icon} />
      </BaseButton>
    </Tip>
  );
}

export function Row({
  label,
  hint,
  children,
  stack,
}: {
  label: string;
  hint?: ReactNode;
  children: ReactNode;
  stack?: boolean;
}) {
  return (
    <div className={cx("py-2", stack ? "grid gap-1.5" : "flex items-center justify-between gap-4")}>
      <div className="min-w-0">
        <div className="font-[560]">{label}</div>
        {hint && <div className="mt-0.5 text-sm text-ink-2">{hint}</div>}
      </div>
      <div className={stack ? "" : "shrink-0"}>{children}</div>
    </div>
  );
}

const FIELD =
  "rounded-md border border-line bg-field text-ink placeholder:text-ink-2 hover:border-steel-3 disabled:opacity-50";
export function Input({ className, ...p }: ComponentProps<"input">) {
  return <input spellCheck={false} {...p} className={cx(FIELD, "h-8 w-full min-w-0 px-2.5", className)} />;
}
export function Area({ className, ...p }: ComponentProps<"textarea">) {
  return (
    <textarea {...p} className={cx(FIELD, "w-full resize-none px-2.5 py-1.5 leading-[19px]", className)} />
  );
}
export function Field({ label, children }: { label: string; children: (id: string) => ReactNode }) {
  const id = useId();
  return (
    <div className="grid gap-1">
      <label htmlFor={id} className="font-[560]">
        {label}
      </label>
      {children(id)}
    </div>
  );
}

export function Select<T extends string>({
  value,
  onChange,
  options,
  label,
  className,
  small,
  disabled,
}: {
  value: T;
  onChange: (v: T) => void;
  options: { value: T; label: string; hint?: string }[];
  label: string;
  className?: string;
  small?: boolean;
  disabled?: boolean;
}) {
  return (
    <BaseSelect.Root
      items={options}
      value={value}
      disabled={disabled}
      onValueChange={(v) => v !== null && onChange(v as T)}
    >
      <BaseSelect.Trigger
        aria-label={label}
        className={cx(
          FIELD,
          "flex items-center justify-between gap-2 px-2.5 text-left",
          small ? "h-7" : "h-8",
          className,
        )}
      >
        <BaseSelect.Value className="truncate" />
        <Icon name="down" size={12} />
      </BaseSelect.Trigger>
      <BaseSelect.Portal>
        <BaseSelect.Positioner sideOffset={4} alignItemWithTrigger={false} className="z-50">
          <BaseSelect.Popup className="rise max-h-[min(360px,var(--available-height))] min-w-[var(--anchor-width)] max-w-96 overflow-y-auto rounded-md bg-tray p-1 text-ink shadow-lift outline-none">
            {options.map((o) => (
              <BaseSelect.Item
                key={o.value}
                value={o.value}
                className="grid grid-cols-[16px_1fr] items-center gap-x-1.5 rounded-sm px-1.5 py-1 outline-none data-[highlighted]:bg-steel data-[highlighted]:text-steel-ink"
              >
                <BaseSelect.ItemIndicator className="col-start-1">
                  <Icon name="check" size={13} />
                </BaseSelect.ItemIndicator>
                <BaseSelect.ItemText className="col-start-2">{o.label}</BaseSelect.ItemText>
                {o.hint && <span className="col-start-2 text-sm opacity-80">{o.hint}</span>}
              </BaseSelect.Item>
            ))}
          </BaseSelect.Popup>
        </BaseSelect.Positioner>
      </BaseSelect.Portal>
    </BaseSelect.Root>
  );
}

/** A steel fader. Double-click puts it back to where it started. */
export function Fader({
  label,
  value,
  min,
  max,
  step = 1,
  zero,
  show,
  onChange,
  onDone,
  disabled,
  bare,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  /** The neutral setting. */
  zero?: number;
  show: (v: number) => string;
  onChange: (v: number) => void;
  onDone?: () => void;
  disabled?: boolean;
  bare?: boolean;
}) {
  return (
    <div
      className={cx("grid items-center gap-x-3", !bare && "grid-cols-[104px_1fr_60px] py-1")}
      onDoubleClick={() => {
        if (zero !== undefined && !disabled) {
          onChange(zero);
          onDone?.();
        }
      }}
    >
      {!bare && <span className={cx("truncate", disabled && "opacity-45")}>{label}</span>}
      <BaseSlider.Root
        value={value}
        min={min}
        max={max}
        step={step}
        disabled={disabled}
        onValueChange={(v) => onChange(v as number)}
        onValueCommitted={() => onDone?.()}
      >
        <BaseSlider.Control className="flex h-6 w-full touch-none items-center data-[disabled]:opacity-45">
          <BaseSlider.Track className="h-1 w-full rounded-sm bg-line">
            <BaseSlider.Indicator className="rounded-sm bg-oxide" />
            <BaseSlider.Thumb
              getAriaLabel={() => label}
              getAriaValueText={(_, v) => show(v)}
              className="h-[18px] w-2.5 rounded-sm border border-steel-3 bg-steel has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-2 has-[:focus-visible]:outline-[var(--focus)] hover:bg-steel-2"
            >
              <span className="pointer-events-none absolute inset-x-[2px] top-1/2 h-px bg-steel-ink" />
            </BaseSlider.Thumb>
          </BaseSlider.Track>
        </BaseSlider.Control>
      </BaseSlider.Root>
      {!bare && (
        <span className={cx("tnum text-right text-ink-2", disabled && "opacity-45")}>{show(value)}</span>
      )}
    </div>
  );
}

export function Switch({
  label,
  checked,
  onChange,
  disabled,
}: {
  label: string;
  checked: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <BaseSwitch.Root
      aria-label={label}
      checked={checked}
      onCheckedChange={onChange}
      disabled={disabled}
      className="flex h-5 w-9 shrink-0 items-center rounded-sm border border-steel-3 bg-field p-px transition-colors data-[checked]:bg-oxide data-[disabled]:opacity-45"
    >
      <BaseSwitch.Thumb className="h-4 w-4 rounded-sm border border-steel-3 bg-steel transition-transform duration-120 data-[checked]:translate-x-4 data-[checked]:border-transparent data-[checked]:bg-tape-ink" />
    </BaseSwitch.Root>
  );
}

export function Check({
  label,
  checked,
  onChange,
  children,
  mixed,
  disabled,
}: {
  label?: string;
  checked: boolean;
  onChange: (v: boolean) => void;
  children?: ReactNode;
  mixed?: boolean;
  disabled?: boolean;
}) {
  const id = useId();
  return (
    <span className="flex min-w-0 items-center gap-2">
      <Checkbox.Root
        id={id}
        aria-label={label}
        checked={checked}
        indeterminate={mixed}
        disabled={disabled}
        onCheckedChange={onChange}
        className="grid h-[18px] w-[18px] shrink-0 place-items-center rounded-sm border border-steel-3 bg-field text-tape-ink data-[checked]:border-oxide data-[checked]:bg-oxide data-[indeterminate]:border-oxide data-[indeterminate]:bg-oxide data-[disabled]:opacity-45"
      >
        <Checkbox.Indicator>
          {mixed ? <span className="block h-0.5 w-2 bg-current" /> : <Icon name="check" size={13} />}
        </Checkbox.Indicator>
      </Checkbox.Root>
      {children && (
        <label htmlFor={id} className="min-w-0">
          {children}
        </label>
      )}
    </span>
  );
}

export function Seg<T extends string | number>({
  value,
  onChange,
  options,
  label,
}: {
  value: T;
  onChange: (v: T) => void;
  options: { value: T; label: string }[];
  label: string;
}) {
  return (
    <div role="group" aria-label={label} className="inline-flex gap-px rounded-md bg-line p-px">
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          aria-pressed={o.value === value}
          onClick={() => onChange(o.value)}
          className={cx(
            "h-[30px] flex-1 whitespace-nowrap rounded-[4px] px-3 font-[560]",
            o.value === value ? "bg-steel text-steel-ink" : "bg-tray text-ink-2 hover:text-ink",
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

export function Modal({
  open,
  onClose,
  title,
  about,
  children,
  foot,
  width = 520,
  flush,
  reads,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  about?: ReactNode;
  children?: ReactNode;
  foot?: ReactNode;
  width?: number;
  flush?: boolean;
  /** Holds only text. */
  reads?: boolean;
}) {
  const first = useRef<HTMLHeadingElement>(null);
  return (
    <Dialog.Root open={open} modal="trap-focus" onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Backdrop className="rise fixed inset-0 top-9 z-40 bg-[var(--shade)]" />
        <Dialog.Popup
          initialFocus={() =>
            first.current?.closest("[role=dialog]")?.querySelector<HTMLElement>("[data-first]") ??
            first.current
          }
          style={{ width }}
          className="rise fixed top-[calc(50%+18px)] left-1/2 z-40 flex max-h-[calc(100vh-60px)] max-w-[calc(100vw-32px)] -translate-x-1/2 -translate-y-1/2 flex-col rounded-lg bg-tray text-ink shadow-lift outline-none"
        >
          <header className="flex items-start gap-3 px-5 pt-4 pb-3">
            <div className="min-w-0 flex-1">
              <Dialog.Title
                ref={first}
                tabIndex={-1}
                className="text-lg font-[650] outline-none [overflow-wrap:anywhere]"
              >
                {title}
              </Dialog.Title>
              {about && <Dialog.Description className="mt-0.5 text-ink-2">{about}</Dialog.Description>}
            </div>
            <Dialog.Close
              aria-label="Close"
              className={cx(buttonLook("quiet", true), "-mt-0.5 -mr-1.5 w-7 px-0")}
            >
              <Icon name="close" />
            </Dialog.Close>
          </header>
          <div
            // A page of text can be scrolled with the keys as well.
            tabIndex={reads ? 0 : undefined}
            className={cx("min-h-0 flex-1 overflow-y-auto outline-offset-[-2px]", !flush && "px-5 pb-4")}
          >
            {children}
          </div>
          {foot && (
            <footer className="flex items-center justify-end gap-2 border-t border-line px-5 py-3">
              {foot}
            </footer>
          )}
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** Progress that is honest about not knowing. */
export function Bar({ value, label }: { value: number | null; label: string }) {
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={value === null ? undefined : Math.round(value * 100)}
      className="h-1.5 w-full overflow-hidden rounded-sm bg-line"
    >
      <div
        className="h-full bg-oxide"
        style={
          value === null
            ? { width: "30%", animation: "work 1.4s linear infinite" }
            : { width: `${Math.round(value * 1000) / 10}%` }
        }
      />
    </div>
  );
}

/** A quiet icon inside something that is already a button. */
export const Icon2 = ({ name }: { name: IconName }) => (
  <span className="text-ink-2">
    <Icon name={name} size={12} />
  </span>
);
