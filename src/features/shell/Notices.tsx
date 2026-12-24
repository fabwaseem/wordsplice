// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { AnimatePresence, motion } from "motion/react";
import { Icon } from "@/components/icons";
import { Btn, IconBtn, Modal } from "@/components/ui";
import { ipc } from "@/lib/ipc";
import { hush, set, useApp } from "@/lib/store";

/** Messages have a row of their own under the toolbar, so they cover nothing. */
export function Notices() {
  const list = useApp((s) => s.notices);
  return (
    <div aria-live="polite" className="shrink-0">
      <AnimatePresence initial={false}>
        {list.map((n) => (
          <motion.div
            key={n.id}
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.16, ease: "easeOut" }}
            className="overflow-hidden"
          >
            <div
              role={n.kind === "error" ? "alert" : undefined}
              className="flex min-h-10 items-center gap-3 border-b border-line bg-tray px-4 py-1.5"
            >
              <span
                className={n.kind === "error" ? "text-grease" : n.kind === "done" ? "text-ok" : "text-ink-2"}
              >
                <Icon name={n.kind === "error" ? "warn" : n.kind === "done" ? "check" : "notes"} />
              </span>
              <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
                <span className="font-[600]">{n.text}</span>{" "}
                {n.hint && <span className="text-ink-2">{n.hint}</span>}
              </span>
              {n.action && (
                <Btn
                  small
                  onClick={() => {
                    n.action?.run();
                    if (!n.stay) hush(n.id);
                  }}
                >
                  {n.action.label}
                </Btn>
              )}
              <IconBtn small icon="close" label="Dismiss" onClick={() => hush(n.id)} />
            </div>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}

export function CloseWarning() {
  const why = useApp((s) => s.closing);
  const stay = () => set({ closing: null });
  const text = {
    recording: ["Stop recording and close?", "What you have recorded so far is kept in the project."],
    export: ["Close while exporting?", "The unfinished file is removed. Your project is safe."],
    import: ["Close while importing?", "The import starts over next time. Your files are safe."],
  }[why ?? "export"] as [string, string];
  return (
    <Modal
      open={!!why}
      onClose={stay}
      width={420}
      title={text[0]}
      about={text[1]}
      foot={
        <>
          <Btn kind="quiet" onClick={stay}>
            Stay here
          </Btn>
          <Btn kind="main" onClick={() => void ipc.finishAndClose()}>
            {why === "recording" ? "Stop and close" : "Close"}
          </Btn>
        </>
      }
    />
  );
}
