import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export interface DeviceInfo {
  id: string;
  name: string;
  sizeBytes: number | null;
  kind: string;
  parentId: string | null;
  removable: boolean | null;
}

function inTauri(): boolean {
  // Tauri 2 exposes IPC internals (not `__TAURI__`, which needs withGlobalTauri).
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function useDevices() {
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const isTauri = inTauri();

  useEffect(() => {
    if (!isTauri) return;
    let mounted = true;
    (async () => {
      setLoading(true);
      setError(null);
      try {
        const result = await invoke<DeviceInfo[]>("list_devices");
        if (mounted) setDevices(result);
      } catch (e) {
        if (mounted) setError(e instanceof Error ? e.message : String(e));
      } finally {
        if (mounted) setLoading(false);
      }
    })();
    return () => {
      mounted = false;
    };
  }, [isTauri]);

  return { devices, loading, error, isTauri };
}
