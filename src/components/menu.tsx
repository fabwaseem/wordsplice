// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { ContextMenu } from "@base-ui/react/context-menu";
import { Menu } from "@base-ui/react/menu";
import type { ReactElement, ReactNode } from "react";
import { action, labelOf } from "@/lib/actions";
import { Icon, type IconName } from "./icons";

export type Entry =
  | string
  | "-"
  | {
      label: string;
      icon?: IconName;
      run?: () => void;
      danger?: boolean;
      off?: boolean;
      sub?: Entry[];
      ticked?: boolean;
    };

const POPUP =
  "rise min-w-52 max-w-80 rounded-md bg-tray p-1 text-ink shadow-lift outline-none max-h-[var(--available-height)] overflow-y-auto";
const ITEM =
  "flex h-7 items-center gap-2 rounded-sm px-2 outline-none data-[highlighted]:bg-steel data-[highlighted]:text-steel-ink data-[popup-open]:bg-bench-2 data-[disabled]:opacity-45";

/** A string is the id of an action; "-" is a line. */
function Entries({ list }: { list: Entry[] }) {
  return list.map((e, i) => {
    // biome-ignore lint/suspicious/noArrayIndexKey: the list is fixed while it is open
    if (e === "-") return <Menu.Separator key={i} className="my-1 h-px bg-line" />;
    if (typeof e === "string") {
      const a = action(e);
      return (
        <Menu.Item
          key={e}
          className={ITEM}
          disabled={a.when ? !a.when() : false}
          onClick={() => void a.run()}
        >
          <span className="w-4">{a.icon && <Icon name={a.icon} />}</span>
          <span className="flex-1 truncate">{labelOf(a)}</span>
          {a.keys && <span className="ml-4 text-sm opacity-75">{a.keys[0]}</span>}
        </Menu.Item>
      );
    }
    if (e.sub)
      return (
        <Menu.SubmenuRoot key={e.label}>
          <Menu.SubmenuTrigger className={ITEM}>
            <span className="w-4">{e.icon && <Icon name={e.icon} />}</span>
            <span className="flex-1">{e.label}</span>
            <Icon name="right" size={12} />
          </Menu.SubmenuTrigger>
          <Menu.Portal>
            <Menu.Positioner className="z-50" sideOffset={2}>
              <Menu.Popup className={POPUP}>
                <Entries list={e.sub} />
              </Menu.Popup>
            </Menu.Positioner>
          </Menu.Portal>
        </Menu.SubmenuRoot>
      );
    return (
      <Menu.Item
        key={e.label}
        className={`${ITEM} ${e.danger ? "text-grease" : ""}`}
        disabled={e.off}
        onClick={e.run}
      >
        <span className="w-4">{e.ticked ? <Icon name="check" /> : e.icon && <Icon name={e.icon} />}</span>
        <span className="flex-1 truncate">{e.label}</span>
      </Menu.Item>
    );
  });
}

export function MenuButton({ trigger, entries }: { trigger: ReactElement; entries: () => Entry[] }) {
  return (
    <Menu.Root>
      <Menu.Trigger render={trigger} />
      <Menu.Portal>
        <Menu.Positioner sideOffset={4} align="start" className="z-50">
          <Menu.Popup className={POPUP}>
            <Entries list={entries()} />
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

export function Context({
  children,
  entries,
  render,
}: {
  children: ReactNode;
  entries: () => Entry[];
  render: ReactElement;
}) {
  return (
    <ContextMenu.Root>
      <ContextMenu.Trigger render={render}>{children}</ContextMenu.Trigger>
      <ContextMenu.Portal>
        <ContextMenu.Positioner className="z-50">
          <ContextMenu.Popup className={POPUP}>
            <Entries list={entries()} />
          </ContextMenu.Popup>
        </ContextMenu.Positioner>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  );
}
