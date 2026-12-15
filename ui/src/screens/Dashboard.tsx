import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Screen } from "../components/Sidebar";
import { SourcePicker, sourceReady, type SourceControls } from "../components/SourcePicker";
import { AccessDeniedGuidance } from "../components/ErrorGuidance";
import { errorText, type DevicesState } from "../hooks/useDevices";
import { formatBytes, selectionFields, type LoadSessionResult, type SessionInfoResult } from "../types";

interface DashboardProps {
  onNavigate: (screen: Screen) => void;
  sourceProps: SourceControls;
  devicesState: DevicesState;
}

const WORKFLOW: { screen: Screen; step: string; title: string; blurb: string }[] = [
  { screen: "Drives", step: "STEP 1", title: "Select source", blurb: "Pick a drive/partition or a read-only disk image file." },
  { screen: "Scan", step: "STEP 2", title: "Scan", blurb: "Read-only scan for FAT32, exFAT and NTFS files — live and deleted." },
  { screen: "Results", step: "STEP 3", title: "Review & recover", blurb: "Filter results and recover files to a separate destination." },
  { screen: "Image", step: "STEP 4", title: "Image media", blurb: "Bit-for-bit image with a bad-sector map (resumable), or carve next." },
];

export function Dashboard({ onNavigate, sourceProps, devicesState }: DashboardProps) {
  const {
    devices,
    loading: devicesLoading,
    error: devicesError,
    isTauri,
    refresh: refreshDevices,
  } = devicesState;
  const [sessionPath, setSessionPath] = useState("");
  const [info, setInfo] = useState<SessionInfoResult | null>(null);
  const [verified, setVerified] = useState<LoadSessionResult | null>(null);
  const [busyAction, setBusyAction] = useState<"info" | "verified" | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function loadInfo() {
    setBusyAction("info");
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
      setBusyAction(null);
    }
  }

  async function loadVerified() {
    setBusyAction("verified");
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
      setBusyAction(null);
    }
  }

  const busy = busyAction !== null;

  return (
    <section>
      <div className="hero">
        <h1>Recover files. Never touch the source.</h1>
        <p>
          Read-only recovery studio: scan drives and disk images, recover files to a separate
          destination, image media with a bad-sector map, and carve deleted files by signature.
          Every destructive action is refused by the engine before it can happen.
        </p>
        <div className="hero-actions">
          <button type="button" className="primary cta" onClick={() => onNavigate("Scan")}>
            Start a scan
          </button>
          <button type="button" onClick={() => onNavigate("Drives")}>
            Browse drives &amp; images
          </button>
          <button type="button" onClick={() => onNavigate("Carve")}>
            Carve deleted files
          </button>
        </div>
      </div>

      <div className="workflow-grid">
        {WORKFLOW.map((s) => (
          <button
            key={s.step}
            type="button"
            className="step-card"
            onClick={() => onNavigate(s.screen)}
          >
            <span className="step-num">{s.step}</span>
            <strong>{s.title}</strong>
            <span className="desc">{s.blurb}</span>
          </button>
        ))}
      </div>

      <div className="panel">
        <p className="panel-title">Safety guarantees — enforced by the backend</p>
        <ul className="safety-list">
          <li><strong>Read-only sources:</strong> drives and images are opened read-only; nothing is ever written to them.</li>
          <li>
            <strong>New-file destinations:</strong> recovered files, images and maps are created
            new and refused on collision with the source; reports are appended atomically, and
            sessions are saved atomically (a prior session file at the same path is replaced) —
            but no output is ever written onto the source.
          </li>
          <li>
            <strong>Verified sessions:</strong> a session is trusted only after{" "}
            <code>verify_source</code> matches the selected source (size + first-1MiB hash);
            a mismatch is refused.
          </li>
          <li>
            <strong>Encrypted NTFS refused;</strong> compressed (LZNT1) data is decompressed
            within strict bounds. Deleted and carved results are unverified guesses.
          </li>
          <li><strong>Recovery is never guaranteed</strong> (TRIM, overwrite, encryption, damage).</li>
        </ul>
      </div>

      <div className="panel">
        <p className="panel-title">Session quick load</p>
        {!isTauri ? (
          <p className="empty-state">
            Not connected to the engine (run in the desktop app to load a session).
          </p>
        ) : (
          <>
            <p>
              <input
                type="text"
                className="mono"
                value={sessionPath}
                onChange={(e) => setSessionPath(e.target.value)}
                placeholder="Path to a scan session file"
                size={52}
              />
            </p>
            <div className="row">
              <button type="button" onClick={() => void loadInfo()} disabled={busy || !sessionPath.trim()}>
                {busyAction === "info" ? "Loading…" : "Show session info"}
              </button>
            </div>
            <p className="mt">Verify against the source it will be used with:</p>
            <SourcePicker
              idPrefix="dash"
              {...sourceProps}
              devices={devices}
              devicesLoading={devicesLoading}
              devicesError={devicesError}
              onRefreshDevices={() => void refreshDevices()}
            />
            <button
              type="button"
              className="primary"
              onClick={() => void loadVerified()}
              disabled={
                busy ||
                !sessionPath.trim() ||
                !sourceReady(sourceProps.kind, sourceProps.deviceId, sourceProps.imagePath)
              }
            >
              {busyAction === "verified" ? "Verifying…" : "Load & verify against source"}
            </button>
            {error && <p className="error">Error: {error}</p>}
            <AccessDeniedGuidance
              error={error}
              onSwitchToImage={() => sourceProps.onKindChange("image")}
              onOpenHelp={() => onNavigate("Help")}
            />
            {info && (
              <p>
                <span className="pill">INFO — SOURCE NOT VERIFIED</span>{" "}
                {info.filesystem}, source size {formatBytes(info.sourceSize)}, {info.entryCount} entries
                (live {info.live}, best-effort {info.bestEffort}, carved {info.carved},
                deleted {info.deleted}).
              </p>
            )}
            {verified && (
              <p>
                {verified.verified && <span className="pill pill-verified">verify_source PASS</span>}{" "}
                {verified.entryCount} entries ({verified.filesystem}, live {verified.live},
                best-effort {verified.bestEffort}, carved {verified.carved},
                deleted {verified.deleted}). Open Results to recover from this session.
              </p>
            )}
          </>
        )}
      </div>
    </section>
  );
}
