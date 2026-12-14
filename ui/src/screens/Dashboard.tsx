import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Screen } from "../components/Sidebar";
import { SourcePicker, sourceReady, type SourceControls } from "../components/SourcePicker";
import { errorText, useDevices } from "../hooks/useDevices";
import { formatBytes, selectionFields, type LoadSessionResult, type SessionInfoResult } from "../types";

interface DashboardProps {
  onNavigate: (screen: Screen) => void;
  sourceProps: SourceControls;
}

const QUICK_ACTIONS: { screen: Screen; title: string; blurb: string }[] = [
  { screen: "Drives", title: "Browse drives", blurb: "List disks/partitions or pick a disk image file." },
  { screen: "Scan", title: "Scan & recover", blurb: "Scan a drive or image read-only, then recover files." },
  { screen: "Image", title: "Create disk image", blurb: "Bit-for-bit image with a bad-sector map (resumable)." },
  { screen: "Carve", title: "Carve deleted files", blurb: "Signature scan for PNG/JPEG/PDF — results are unverified." },
  { screen: "Results", title: "Results & sessions", blurb: "Recover from the last scan or a saved session." },
  { screen: "Settings", title: "Settings", blurb: "Engine info, safety status and default preferences." },
];

export function Dashboard({ onNavigate, sourceProps }: DashboardProps) {
  const { devices, isTauri } = useDevices();
  const [sessionPath, setSessionPath] = useState("");
  const [info, setInfo] = useState<SessionInfoResult | null>(null);
  const [verified, setVerified] = useState<LoadSessionResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function loadInfo() {
    setBusy(true);
    setError(null);
    setInfo(null);
    setVerified(null);
    try {
      const res = await invoke<SessionInfoResult>("session_info", {
        request: { sessionPath: sessionPath.trim() },
      });
      setInfo(res);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  async function loadVerified() {
    setBusy(true);
    setError(null);
    setVerified(null);
    try {
      const res = await invoke<LoadSessionResult>("load_session", {
        request: { ...selectionFields(sourceProps), sessionPath: sessionPath.trim() },
      });
      setVerified(res);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <section>
      <h1>Dashboard</h1>
      <p>
        Read-only recovery studio: scan drives and disk images, recover files to a separate
        destination, image media with a bad-sector map, and carve deleted files by signature.
      </p>

      <div className="quick-actions">
        {QUICK_ACTIONS.map((a) => (
          <button
            key={a.screen}
            type="button"
            className="card"
            onClick={() => onNavigate(a.screen)}
          >
            <strong>{a.title}</strong>
            <span>{a.blurb}</span>
          </button>
        ))}
      </div>

      <h2>Safety rules (enforced by the backend)</h2>
      <ul>
        <li>Sources are always opened read-only — nothing is written to a drive or image.</li>
        <li>
          Every output (recovered file, image, map, report, session) must be a new file that
          does not exist yet and must not collide with the source.
        </li>
        <li>
          Sessions are verified against the selected source (size + first-1MiB hash) before
          they are trusted; a mismatch is refused.
        </li>
        <li>Encrypted NTFS data is refused. Deleted and carved results are unverified guesses.</li>
        <li>Recovery is never guaranteed (TRIM, overwrite, encryption, damage).</li>
      </ul>

      <h2>Session summary</h2>
      {!isTauri ? (
        <p className="empty-state">
          Not connected to the engine (run in the desktop app to load a session).
        </p>
      ) : (
        <>
          <p>
            <input
              type="text"
              value={sessionPath}
              onChange={(e) => setSessionPath(e.target.value)}
              placeholder="Path to a scan session file"
              size={52}
            />
          </p>
          <button type="button" onClick={() => void loadInfo()} disabled={busy || !sessionPath.trim()}>
            {busy && !verified ? "Loading…" : "Show session info"}
          </button>{" "}
          <SourcePicker idPrefix="dash" {...sourceProps} devices={devices} />
          <button
            type="button"
            onClick={() => void loadVerified()}
            disabled={
              busy ||
              !sessionPath.trim() ||
              !sourceReady(sourceProps.kind, sourceProps.deviceId, sourceProps.imagePath)
            }
          >
            Load &amp; verify against source
          </button>
          {error && <p className="error">Error: {error}</p>}
          {info && (
            <p>
              Info (source NOT verified): {info.filesystem}, source size{" "}
              {formatBytes(info.sourceSize)}, {info.entryCount} entries (live {info.live},
              best-effort {info.bestEffort}, carved {info.carved}, deleted {info.deleted}).
            </p>
          )}
          {verified && (
            <p>
              Source verified — {verified.entryCount} entries ({verified.filesystem}, live{" "}
              {verified.live}, best-effort {verified.bestEffort}, carved {verified.carved},
              deleted {verified.deleted}). Open Results to recover from this session.
            </p>
          )}
        </>
      )}
    </section>
  );
}
