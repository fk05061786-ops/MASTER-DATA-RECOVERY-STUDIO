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

interface LoadSessionResult extends SessionInfo {
  verified: boolean;
}

interface RecoverFromSessionResult {
  filesystem: string;
  confidence: string;
  bytesWritten: number;
  outputName: string;
}

type Source = "device" | "image";

export function Results() {
  const { devices, isTauri } = useDevices();
  const [sessionPath, setSessionPath] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [info, setInfo] = useState<SessionInfo | null>(null);
  const [source, setSource] = useState<Source>("device");
  const [deviceId, setDeviceId] = useState("");
  const [imagePath, setImagePath] = useState("");
  const [verifying, setVerifying] = useState(false);
  const [verifyError, setVerifyError] = useState<string | null>(null);
  const [verified, setVerified] = useState<LoadSessionResult | null>(null);
  const [recovering, setRecovering] = useState(false);
  const [recoverError, setRecoverError] = useState<string | null>(null);
  const [recoverResult, setRecoverResult] = useState<RecoverFromSessionResult | null>(null);
  const [selectedEntryPath, setSelectedEntryPath] = useState("");
  const [outputPath, setOutputPath] = useState("");
  const [reportPath, setReportPath] = useState("");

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

  async function loadVerified() {
    setVerifying(true);
    setVerifyError(null);
    setVerified(null);
    try {
      const base =
        source === "device"
          ? { deviceId: deviceId || null, imagePath: null }
          : { imagePath: imagePath || null, deviceId: null };
      const res = await invoke<LoadSessionResult>("load_session", {
        request: { ...base, sessionPath: sessionPath.trim() },
      });
      setVerified(res);
    } catch (e) {
      setVerifyError(e instanceof Error ? e.message : String(e));
    } finally {
      setVerifying(false);
    }
  }

  async function runRecoverFromSession() {
    if (!selectedEntryPath.trim() || !outputPath.trim()) return;
    setRecovering(true);
    setRecoverError(null);
    setRecoverResult(null);
    try {
      const base =
        source === "device"
          ? { deviceId: deviceId || null, imagePath: null }
          : { imagePath: imagePath || null, deviceId: null };
      const res = await invoke<RecoverFromSessionResult>("recover_from_session", {
        request: {
          ...base,
          sessionPath: sessionPath.trim(),
          entryPath: selectedEntryPath.trim(),
          outputPath: outputPath.trim(),
          reportPath: reportPath.trim() || null,
        },
      });
      setRecoverResult(res);
    } catch (e) {
      setRecoverError(e instanceof Error ? e.message : String(e));
    } finally {
      setRecovering(false);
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
          <h2>Load &amp; verify against source</h2>
          <p>
            Verifies the session belongs to the selected source (size + first-1MiB hash) before
            trusting it.
          </p>
          <label>
            <input
              type="radio"
              name="vsource"
              checked={source === "device"}
              onChange={() => setSource("device")}
            />{" "}
            Device
          </label>{" "}
          <label>
            <input
              type="radio"
              name="vsource"
              checked={source === "image"}
              onChange={() => setSource("image")}
            />{" "}
            Image file
          </label>
          {source === "device" ? (
            <p>
              <select value={deviceId} onChange={(e) => setDeviceId(e.target.value)}>
                <option value="">Select a device…</option>
                {devices.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name} ({d.id})
                  </option>
                ))}
              </select>
            </p>
          ) : (
            <p>
              <input
                type="text"
                value={imagePath}
                onChange={(e) => setImagePath(e.target.value)}
                placeholder="Path to source image (.img)"
                size={48}
              />
            </p>
          )}
          <button
            type="button"
            onClick={loadVerified}
            disabled={
              verifying ||
              !sessionPath.trim() ||
              (source === "device" ? !deviceId : !imagePath.trim())
            }
          >
            {verifying ? "Verifying…" : "Load & verify session"}
          </button>
          {verifyError && <p className="error">Error: {verifyError}</p>}
          {verified && (
            <p>
              Source verified — {verified.entryCount} entries ({verified.filesystem}, live{" "}
              {verified.live}, best-effort {verified.bestEffort}, carved {verified.carved},
              deleted {verified.deleted})
            </p>
          )}
          {verified && (
            <>
              <h2>Recover from verified session</h2>
              <p>
                Select an entry path from the session to recover. The output file must not exist
                yet and must not be on the source image/device.
              </p>
              <p>
                <input
                  type="text"
                  value={selectedEntryPath}
                  onChange={(e) => setSelectedEntryPath(e.target.value)}
                  placeholder="Entry path from session (e.g. /dir/file.txt)"
                  size={48}
                />
              </p>
              <p>
                <input
                  type="text"
                  value={outputPath}
                  onChange={(e) => setOutputPath(e.target.value)}
                  placeholder="Destination file path (new file)"
                  size={48}
                />
              </p>
              <p>
                <input
                  type="text"
                  value={reportPath}
                  onChange={(e) => setReportPath(e.target.value)}
                  placeholder="Report file path (optional, appended)"
                  size={48}
                />
              </p>
              <button
                type="button"
                onClick={runRecoverFromSession}
                disabled={
                  recovering ||
                  !selectedEntryPath.trim() ||
                  !outputPath.trim() ||
                  !sessionPath.trim() ||
                  (source === "device" ? !deviceId : !imagePath.trim())
                }
              >
                {recovering ? "Recovering…" : "Recover from session"}
              </button>
              {recoverError && <p className="error">Error: {recoverError}</p>}
              {recoverResult && (
                <p>
                  Wrote {formatBytes(recoverResult.bytesWritten)} to {recoverResult.outputName} (
                  {recoverResult.filesystem}, {recoverResult.confidence}
                  {recoverResult.confidence === "Live" ? "" : " — UNVERIFIED"})
                </p>
              )}
            </>
          )}
        </>
      )}
    </section>
  );
}
