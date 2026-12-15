import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DeviceInfo } from "../types";

export function inTauri(): boolean {
  // Tauri 2 exposes IPC internals (not `__TAURI__`, which needs withGlobalTauri).
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/** True when a backend error says Windows denied raw-device access. */
export function isAccessDeniedError(text: string): boolean {
  return /access is denied|os error 5/i.test(text);
}

export function isWindowsPlatform(): boolean {
  return typeof navigator !== "undefined" && /Win/.test(navigator.userAgent);
}

export function useDevices() {
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const isTauri = inTauri();
  // Incremented per refresh so a slow earlier request cannot overwrite a
  // newer result (navigation + manual refresh can overlap).
  const requestSeq = useRef(0);

  const refresh = useCallback(async () => {
    if (!inTauri()) return;
    const seq = ++requestSeq.current;
    setLoading(true);
    setError(null);
    try {
      const result = await invoke<DeviceInfo[]>("list_devices");
      if (seq !== requestSeq.current) return;
      setDevices(Array.isArray(result) ? result : []);
    } catch (e) {
      if (seq !== requestSeq.current) return;
      setError(errorText(e));
    } finally {
      if (seq === requestSeq.current) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  return { devices, loading, error, isTauri, refresh };
}

export type DevicesState = ReturnType<typeof useDevices>;
