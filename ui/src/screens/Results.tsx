import { useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { ScanContext } from "../App";
import type { Screen } from "../components/Sidebar";
import { SourcePicker, sourceReady, type SourceControls } from "../components/SourcePicker";
import { errorText, useDevices } from "../hooks/useDevices";
import { useOperation } from "../hooks/useOperation";
import { dedupeName, entryName, joinPath, sanitizeFileName } from "../lib/paths";
import { loadPrefs } from "../lib/prefs";
import {
  formatBytes,
  selectionFields,
  type LoadSessionResult,
  type RecoverFromSessionResult,
  type RecoverResultInfo,
  type SaveSessionResult,
  type ScanEntryInfo,
  type SessionInfoResult,
} from "../types";

interface ResultsProps {
  sourceProps: SourceControls;
  scanCtx: ScanContext | null;
  onNavigate: (screen: Screen) => void;
}

interface OpLogEntry {
  path: string;
  ok: boolean;
  message: string;
}

type StateFilter = "all" | "live" | "deleted";

export function Results({ sourceProps, scanCtx, onNavigate }: ResultsProps) {
  const { devices, isTauri } = useDevices();
  const { progress, begin, end, cancel } = useOperation(isTauri);
  const prefs = useMemo(() => loadPrefs(), []);

  // --- scan results / recover state ---
  const [search, setSearch] = useState("");
  const [stateFilter, setStateFilter] = useState<StateFilter>("all");
  const [confFilter, setConfFilter] = useState<string>("all");
  const [checked, setChecked] = useState<Set<number>>(new Set());
  const [destFolder, setDestFolder] = useState(prefs.defaultDestFolder);
  const [reportEnabled, setReportEnabled] = useState(prefs.reportByDefault);
  const [reportPath, setReportPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [busyLabel, setBusyLabel] = useState("");
  const [opLog, setOpLog] = useState<OpLogEntry[]>([]);

  // --- session state ---
  const [sessionPath, setSessionPath] = useState("");
  const [sessionBusy, setSessionBusy] = useState(false);
  const [sessionError, setSessionError] = useState<string | null>(null);
  const [info, setInfo] = useState<SessionInfoResult | null>(null);
  const [verified, setVerified] = useState<LoadSessionResult | null>(null);
  const [savedSession, setSavedSession] = useState<SaveSessionResult | null>(null);
  const [sessEntryPath, setSessEntryPath] = useState("");
  const [sessOutputPath, setSessOutputPath] = useState("");
  const [sessReportEnabled, setSessReportEnabled] = useState(prefs.reportByDefault);
  const [sessReportPath, setSessReportPath] = useState("");
  const [sessRecoverResult, setSessRecoverResult] = useState<RecoverFromSessionResult | null>(null);

  const entries = scanCtx?.result.entries ?? [];
  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return entries
      .map((e, i) => ({ e, i }))
      .filter(({ e }) => {
        if (q && !e.path.toLowerCase().includes(q) && !entryName(e.path).toLowerCase().includes(q))
          return false;
        if (stateFilter === "live" && e.deleted) return false;
        if (stateFilter === "deleted" && !e.deleted) return false;
        if (confFilter !== "all" && e.confidence !== confFilter) return false;
        return true;
      });
  }, [entries, search, stateFilter, confFilter]);

  function toggleChecked(i: number, on: boolean) {
    setChecked((prev) => {
      const next = new Set(prev);
      if (on) next.add(i);
      else next.delete(i);
      return next;
    });
  }

  function effectiveReportPath(): string | null {
    if (!reportEnabled) return null;
    const p = reportPath.trim();
    if (p) return p;
    return destFolder.trim() ? joinPath(destFolder, "mdrs-recovery-report.txt") : null;
  }

  async function recoverBatch(targets: { e: ScanEntryInfo; i: number }[]) {
    if (!scanCtx || targets.length === 0 || !destFolder.trim()) return;
    const fields = selectionFields(scanCtx.selection);
    const report = effectiveReportPath();
    const taken = new Set<string>();
    setBusy(true);
    setOpLog([]);
    setSessionError(null);
    for (let n = 0; n < targets.length; n++) {
      const { e } = targets[n];
      setBusyLabel(`Recovering ${n + 1} of ${targets.length}: ${e.path}`);
      const operationId = begin();
      const outName = dedupeName(sanitizeFileName(entryName(e.path)), taken);
      try {
        const res = await invoke<RecoverResultInfo>("recover", {
          request: {
            ...fields,
            entryPath: e.path,
            outputPath: joinPath(destFolder, outName),
            reportPath: report,
            operationId,
          },
        });
        setOpLog((log) => [
          ...log,
          {
            path: e.path,
            ok: true,
            message: `Wrote ${formatBytes(res.bytesWritten)} to ${res.outputName} (${res.filesystem}, ${res.confidence}${
              res.confidence === "Live" ? "" : " — UNVERIFIED"
            })`,
          },
        ]);
      } catch (err) {
        setOpLog((log) => [
          ...log,
          { path: e.path, ok: false, message: errorText(err) },
        ]);
      } finally {
        end(operationId);
      }
    }
    setBusy(false);
    setBusyLabel("");
  }

  function recoverSelected() {
    void recoverBatch(filtered.filter(({ i }) => checked.has(i)));
  }

  function recoverAllShown() {
    void recoverBatch(filtered);
  }

  // --- session actions ---

  async function loadSummary() {
    setSessionBusy(true);
    setSessionError(null);
    setInfo(null);
    try {
      const res = await invoke<SessionInfoResult>("session_info", {
        request: { sessionPath: sessionPath.trim() },
      });
      setInfo(res);
    } catch (e) {
      setSessionError(errorText(e));
    } finally {
      setSessionBusy(false);
    }
  }

  async function saveSession() {
    const operationId = begin();
    setSessionBusy(true);
    setSessionError(null);
    setSavedSession(null);
    try {
      const res = await invoke<SaveSessionResult>("save_session", {
        request: {
          ...selectionFields(sourceProps),
          sessionPath: sessionPath.trim(),
          operationId,
        },
      });
      setSavedSession(res);
    } catch (e) {
      setSessionError(errorText(e));
    } finally {
      end(operationId);
      setSessionBusy(false);
    }
  }

  async function loadVerified() {
    setSessionBusy(true);
    setSessionError(null);
    setVerified(null);
    try {
      const res = await invoke<LoadSessionResult>("load_session", {
        request: { ...selectionFields(sourceProps), sessionPath: sessionPath.trim() },
      });
      setVerified(res);
    } catch (e) {
      setSessionError(errorText(e));
    } finally {
      setSessionBusy(false);
    }
  }

  async function runRecoverFromSession() {
    const operationId = begin();
    setSessionBusy(true);
    setSessionError(null);
    setSessRecoverResult(null);
    try {
      const res = await invoke<RecoverFromSessionResult>("recover_from_session", {
        request: {
          ...selectionFields(sourceProps),
          sessionPath: sessionPath.trim(),
          entryPath: sessEntryPath.trim(),
          outputPath: sessOutputPath.trim(),
          reportPath: sessReportEnabled ? sessReportPath.trim() || null : null,
          operationId,
        },
      });
      setSessRecoverResult(res);
    } catch (e) {
      setSessionError(errorText(e));
    } finally {
      end(operationId);
      setSessionBusy(false);
    }
  }

  const selectedCount = filtered.filter(({ i }) => checked.has(i)).length;
  const firstChecked = filtered.find(({ i }) => checked.has(i));
  const sessionSourceReady = sourceReady(
    sourceProps.kind,
    sourceProps.deviceId,
    sourceProps.imagePath,
  );

  return (
    <section>
      <h1>Results</h1>

      <h2>Last scan</h2>
      {!isTauri ? (
        <p className="empty-state">
          Not connected to the engine (run in the desktop app to scan and recover).
        </p>
      ) : !scanCtx ? (
        <>
          <p className="empty-state">No scan yet in this session.</p>
          <button type="button" onClick={() => onNavigate("Scan")}>
            Go to Scan
          </button>
        </>
      ) : (
        <>
          <p>
            Filesystem: {scanCtx.result.filesystem} — {entries.length} entries from{" "}
            {scanCtx.selection.kind === "device"
              ? `device ${scanCtx.selection.deviceId}`
              : scanCtx.selection.imagePath}
          </p>
          <div className="filters">
            <input
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search path or name…"
              size={28}
            />
            <select
              value={stateFilter}
              onChange={(e) => setStateFilter(e.target.value as StateFilter)}
              aria-label="State filter"
            >
              <option value="all">All states</option>
              <option value="live">Live only</option>
              <option value="deleted">Deleted only</option>
            </select>
            <select
              value={confFilter}
              onChange={(e) => setConfFilter(e.target.value)}
              aria-label="Confidence filter"
            >
              <option value="all">All confidences</option>
              <option value="Live">Live</option>
              <option value="BestEffortGuess">BestEffortGuess</option>
              <option value="Carved">Carved</option>
            </select>
            <button
              type="button"
              onClick={() => setChecked(new Set(filtered.map(({ i }) => i)))}
            >
              Select all shown
            </button>
            <button type="button" onClick={() => setChecked(new Set())}>
              Clear selection
            </button>
          </div>
          <p>
            Showing {filtered.length} of {entries.length} entries
            {selectedCount > 0 ? ` — ${selectedCount} selected` : ""}
          </p>
          {filtered.length === 0 ? (
            <p className="empty-state">No entries match the current search/filter.</p>
          ) : (
            <table className="device-table">
              <thead>
                <tr>
                  <th>Recover</th>
                  <th>Name</th>
                  <th>Path</th>
                  <th>Size</th>
                  <th>Status</th>
                  <th>Confidence</th>
                  <th>First cluster</th>
                </tr>
              </thead>
              <tbody>
                {filtered.map(({ e, i }) => (
                  <tr key={`${i}-${e.path}`}>
                    <td>
                      <input
                        type="checkbox"
                        checked={checked.has(i)}
                        onChange={(ev) => toggleChecked(i, ev.target.checked)}
                        aria-label={`Select ${e.path}`}
                      />
                    </td>
                    <td>{entryName(e.path)}</td>
                    <td>{e.path}</td>
                    <td>{formatBytes(e.sizeBytes)}</td>
                    <td>{e.deleted ? "Deleted" : "Live"}</td>
                    <td>
                      {e.confidence}
                      {e.confidence === "Live" ? "" : " (UNVERIFIED)"}
                    </td>
                    <td>{e.firstCluster}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <p className="warn-note">
            The backend does not expose per-entry encrypted/compressed flags: encrypted NTFS
            data is refused at recovery time and compressed (LZNT1) data is decompressed by
            the engine. Deleted and carved entries are unverified guesses.
          </p>

          <h2>Recover</h2>
          <p>
            Destination folder (must exist; each file is written new and must not collide with
            the source — enforced by the backend).
          </p>
          <p>
            <input
              type="text"
              value={destFolder}
              onChange={(e) => setDestFolder(e.target.value)}
              placeholder="Destination folder path"
              size={52}
            />
          </p>
          <p>
            <label>
              <input
                type="checkbox"
                checked={reportEnabled}
                onChange={(e) => setReportEnabled(e.target.checked)}
              />{" "}
              Write recovery report
            </label>{" "}
            {reportEnabled && (
              <input
                type="text"
                value={reportPath}
                onChange={(e) => setReportPath(e.target.value)}
                placeholder={
                  destFolder.trim()
                    ? joinPath(destFolder, "mdrs-recovery-report.txt")
                    : "Report file path (appended)"
                }
                size={44}
              />
            )}
          </p>
          <button
            type="button"
            onClick={recoverSelected}
            disabled={busy || selectedCount === 0 || !destFolder.trim()}
          >
            Recover selected ({selectedCount})
          </button>{" "}
          <button
            type="button"
            onClick={recoverAllShown}
            disabled={busy || filtered.length === 0 || !destFolder.trim()}
          >
            Recover all shown ({filtered.length})
          </button>{" "}
          {busy && (
            <button type="button" onClick={() => void cancel()}>
              Cancel current
            </button>
          )}
          {busy && (
            <p>
              {busyLabel}
              {progress ? ` — ${progress.stage} ${progress.done}${progress.total > 0 ? ` / ${progress.total}` : ""}` : ""}
            </p>
          )}
          {opLog.length > 0 && (
            <ul>
              {opLog.map((l, idx) => (
                <li key={idx} className={l.ok ? undefined : "error"}>
                  {l.path}: {l.message}
                </li>
              ))}
            </ul>
          )}
        </>
      )}

      <h2>Session summary &amp; session recovery</h2>
      {!isTauri ? (
        <p className="empty-state">Sessions require the desktop app engine.</p>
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
          <p>
            <button type="button" onClick={() => void loadSummary()} disabled={sessionBusy || !sessionPath.trim()}>
              Show session info
            </button>{" "}
            <button
              type="button"
              onClick={() => void saveSession()}
              disabled={sessionBusy || !sessionPath.trim() || !sessionSourceReady}
            >
              Save session for selected source (rescans read-only)
            </button>
          </p>
          {sessionError && <p className="error">Error: {sessionError}</p>}
          {savedSession && (
            <p>
              Saved {savedSession.entryCount} entries ({savedSession.filesystem}, source{" "}
              {formatBytes(savedSession.sourceSize)}) to {savedSession.sessionName}.
            </p>
          )}
          {info && (
            <p>
              Info (source NOT verified): {info.filesystem}, source size{" "}
              {formatBytes(info.sourceSize)}, {info.entryCount} entries (live {info.live},
              best-effort {info.bestEffort}, carved {info.carved}, deleted {info.deleted}).
            </p>
          )}
          <SourcePicker idPrefix="results-session" {...sourceProps} devices={devices} />
          <button
            type="button"
            onClick={() => void loadVerified()}
            disabled={sessionBusy || !sessionPath.trim() || !sessionSourceReady}
          >
            {sessionBusy ? "Working…" : "Load & verify session"}
          </button>
          {busy && (
            <button type="button" onClick={() => void cancel()}>
              Cancel
            </button>
          )}
          {verified && (
            <p>
              Source verified — {verified.entryCount} entries ({verified.filesystem}, live{" "}
              {verified.live}, best-effort {verified.bestEffort}, carved {verified.carved},
              deleted {verified.deleted}).
            </p>
          )}
          {sessionBusy && progress && (
            <p>
              {progress.stage}: {progress.done}
              {progress.total > 0 ? ` / ${progress.total}` : ""}
            </p>
          )}
          {verified && (
            <>
              <h3>Recover from verified session</h3>
              <p>
                Output must be a new file, not on the source. The session is re-verified
                against the source by the backend before recovering.
              </p>
              <p>
                <input
                  type="text"
                  value={sessEntryPath}
                  onChange={(e) => setSessEntryPath(e.target.value)}
                  placeholder="Entry path from session (e.g. /dir/file.txt)"
                  size={52}
                />{" "}
                {firstChecked && (
                  <button type="button" onClick={() => setSessEntryPath(firstChecked.e.path)}>
                    Use first selected scan entry
                  </button>
                )}
              </p>
              <p>
                <input
                  type="text"
                  value={sessOutputPath}
                  onChange={(e) => setSessOutputPath(e.target.value)}
                  placeholder="Destination file path (new file)"
                  size={52}
                />
              </p>
              <p>
                <label>
                  <input
                    type="checkbox"
                    checked={sessReportEnabled}
                    onChange={(e) => setSessReportEnabled(e.target.checked)}
                  />{" "}
                  Write recovery report
                </label>{" "}
                {sessReportEnabled && (
                  <input
                    type="text"
                    value={sessReportPath}
                    onChange={(e) => setSessReportPath(e.target.value)}
                    placeholder="Report file path (appended)"
                    size={44}
                  />
                )}
              </p>
              <button
                type="button"
                onClick={() => void runRecoverFromSession()}
                disabled={
                  sessionBusy ||
                  !sessEntryPath.trim() ||
                  !sessOutputPath.trim() ||
                  !sessionPath.trim() ||
                  !sessionSourceReady
                }
              >
                Recover from session
              </button>
              {sessRecoverResult && (
                <p>
                  Wrote {formatBytes(sessRecoverResult.bytesWritten)} to{" "}
                  {sessRecoverResult.outputName} ({sessRecoverResult.filesystem},{" "}
                  {sessRecoverResult.confidence}
                  {sessRecoverResult.confidence === "Live" ? "" : " — UNVERIFIED"})
                </p>
              )}
            </>
          )}
        </>
      )}
    </section>
  );
}
