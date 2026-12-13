import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { formatBytes } from "../types";
import { useDevices } from "../hooks/useDevices";

interface SessionInfo {
  filesystem: string;
  sourceSize: number;
  entryCount: number;
  live: number;
  bestEffort: number;
  carved: number;
  deleted: number;
}

export function Results() {
  const { isTauri } = useDevices();
  const [sessionPath, setSessionPath] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [info, setInfo] = useState<SessionInfo | null>(null);

  async function loadSummary() {
    setLoading(true);
    setError(null);
    setInfo(null);
    try {
      const res = await invoke<SessionInfo>("session_info", {
        request: { sessionPath: sessionPath.trim() },
      });
      setInfo(res);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  return (
    <section>
      <h1>Results</h1>
      <p>Recovered files and their verification status will appear here.</p>
      <h2>Session summary</h2>
      {!isTauri ? (
        <p className="empty-state">Not connected to engine yet (run in Tauri to load a session)</p>
      ) : (
        <>
          <p>
            <input
              type="text"
              value={sessionPath}
              onChange={(e) => setSessionPath(e.target.value)}
              placeholder="Path to a scan session file"
              size={48}
            />
          </p>
          <button type="button" onClick={loadSummary} disabled={loading || !sessionPath.trim()}>
            {loading ? "Loading…" : "Load session summary"}
          </button>
          {error && <p className="error">Error: {error}</p>}
          {info && (
            <>
              <p>
                Filesystem: {info.filesystem} — source size {formatBytes(info.sourceSize)},{" "}
                {info.entryCount} entries (live {info.live}, best-effort {info.bestEffort},
                carved {info.carved}, deleted {info.deleted})
              </p>
              <p className="sample-note">
                Summary only — the session was parsed read-only; source identity was NOT verified
                against any image or device here.
              </p>
            </>
          )}
        </>
      )}
    </section>
  );
}
