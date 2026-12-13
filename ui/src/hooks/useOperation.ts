import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export interface ProgressEvent {
  operationId: string;
  stage: string;
  done: number;
  total: number;
  badBytes: number;
}

export function newOperationId(): string {
  return typeof crypto !== "undefined" && "randomUUID" in crypto
    ? crypto.randomUUID()
    : `${Date.now()}-${Math.random().toString(36).slice(2)}`;
}

export function useOperation(isTauri: boolean) {
  const [progress, setProgress] = useState<ProgressEvent | null>(null);
  const active = useRef<string | null>(null);

  useEffect(() => {
    if (!isTauri) return;
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    listen<ProgressEvent>("progress", (event) => {
      if (event.payload.operationId === active.current) {
        setProgress(event.payload);
      }
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [isTauri]);

  function begin(): string {
    const id = newOperationId();
    active.current = id;
    setProgress(null);
    return id;
  }

  function end(id: string) {
    if (active.current === id) active.current = null;
  }

  async function cancel(): Promise<void> {
    if (!active.current) return;
    await invoke<boolean>("cancel", { operationId: active.current });
  }

  return { progress, begin, end, cancel };
}
