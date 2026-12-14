import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DeviceInfo } from "../types";

export function inTauri(): boolean {
  // Tauri 2 exposes IPC internals (not `__TAURI__`, which needs withGlobalTauri).
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

export function useDevices() {
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const isTauri = inTauri();

  const refresh = useCallback(async () => {
    if (!inTauri()) return;
    setLoading(true);
    setError(null);
    try {
      const result = await invoke<DeviceInfo[]>("list_devices");
      setDevices(result);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  return { devices, loading, error, isTauri, refresh };
}
