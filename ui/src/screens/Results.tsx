import { useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { ScanContext } from "../App";
import type { Screen } from "../components/Sidebar";
import {
  SourcePicker,
  describeSource,
  sourceReady,
  type SourceControls,
} from "../components/SourcePicker";
import { AccessDeniedGuidance } from "../components/ErrorGuidance";
import { PreviewModal } from "../components/PreviewModal";
import { errorText, isAccessDeniedError, type DevicesState } from "../hooks/useDevices";
import { useOperation } from "../hooks/useOperation";
import { dedupeName, entryName, joinPath, sanitizeFileName } from "../lib/paths";
import { loadPrefs } from "../lib/prefs";
import {
  formatBytes,
  selectionFields,
  type LoadSessionResult,
  type PreviewResultInfo,
  type RecoverFromSessionResult,
  type RecoverResultInfo,
  type SaveSessionResult,
  type ScanEntryInfo,
  type SessionInfoResult,
} from "../types";

interface ResultsProps {
  sourceProps: SourceControls;
  devicesState: DevicesState;
  scanCtx: ScanContext | null;
  onNavigate: (screen: Screen) => void;
}

interface OpLogEntry {
  path: string;
  ok: boolean;
  message: string;
}

type ChipFilter = "all" | "live" | "deleted" | "unverified";

export function Results({ sourceProps, devicesState, scanCtx, onNavigate }: ResultsProps) {
  const {
    devices,
    loading: devicesLoading,
    error: devicesError,
    isTauri,
    refresh: refreshDevices,
  } = devicesState;
  const { progress, begin, end, cancel } = useOperation(isTauri);
  const prefs = useMemo(() => loadPrefs(), []);

  // --- scan results / recover state ---
  const [search, setSearch] = useState("");
  const [chip, setChip] = useState<ChipFilter>("all");
  const [checked, setChecked] = useState<Set<number>>(new Set());
  const [destFolder, setDestFolder] = useState(prefs.defaultDestFolder);
  const [reportEnabled, setReportEnabled] = useState(prefs.reportByDefault);
  const [reportPath, setReportPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [busyLabel, setBusyLabel] = useState("");
  const [opLog, setOpLog] = useState<OpLogEntry[]>([]);
  const [previewTitle, setPreviewTitle] = useState<string | null>(null);
  const [previewResult, setPreviewResult] = useState<PreviewResultInfo | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);

  // --- session drawer state ---
  const [sessionOpen, setSessionOpen] = useState(false);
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
  const counts = useMemo(
    () => ({
      all: entries.length,
      live: entries.filter((e) => !e.deleted).length,
      deleted: entries.filter((e) => e.deleted).length,
      unverified: entries.filter((e) => e.confidence !== "Live").length,
    }),
    [entries],
  );
  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return entries
      .map((e, i) => ({ e, i }))
      .filter(({ e }) => {
        if (q && !e.path.toLowerCase().includes(q) && !entryName(e.path).toLowerCase().includes(q))
          return false;
        if (chip === "live" && e.deleted) return false;
        if (chip === "deleted" && !e.deleted) return false;
        if (chip === "unverified" && e.confidence === "Live") return false;
        return true;
      });
  }, [entries, search, chip]);

  function toggleChecked(i: number, on: boolean) {
    setChecked((prev) => {
      const next = new Set(prev);
      if (on) next.add(i);
      else next.delete(i);
      return next;
    });
  }

  const allShownChecked =
    filtered.length > 0 && filtered.every(({ i }) => checked.has(i));

  function toggleSelectAllShown(on: boolean) {
    setChecked((prev) => {
      const next = new Set(prev);
      for (const { i } of filtered) {
        if (on) next.add(i);
        else next.delete(i);
      }
      return next;
    });
  }

  function effectiveReportPath(): string | null {
    if (!reportEnabled) return null;
    const p = reportPath.trim();
    if (p) return p;
    return destFolder.trim() ? joinPath(destFolder, "mdrs-recovery-report.txt") : null;
  }

  async function runPreview(e: ScanEntryInfo) {
    if (!scanCtx) return;
    setPreviewTitle(e.path);
    setPreviewResult(null);
    setPreviewError(null);
    setPreviewLoading(true);
    try {
      const res = await invoke<PreviewResultInfo>("preview_entry", {
        request: { ...selectionFields(scanCtx.selection), entryPath: e.path },
      });
      setPreviewResult(res);
    } catch (err) {
      setPreviewError(errorText(err));
    } finally {
      setPreviewLoading(false);
    }
  }

  async function recoverBatch(targets: { e: ScanEntryInfo; i: number }[]) {
    if (!scanCtx || targets.length === 0 || !destFolder.trim()) return;
    const fields = selectionFields(scanCtx.selection);
    const report = effectiveReportPath();
    const taken = new Set<string>();
    setBusy(true);
    setSessionOpen(false);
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
              res.confidence.toLowerCase() === "live" ? "" : " — UNVERIFIED"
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
  const anyBusy = busy || sessionBusy;
  const liveSourceDesc = describeSource(
    sourceProps.kind,
    sourceProps.deviceId,
    sourceProps.imagePath,
  );
  const scanSourceDesc = scanCtx
    ? describeSource(scanCtx.selection.kind, scanCtx.selection.deviceId, scanCtx.selection.imagePath)
    : null;
  const sourceMismatch = scanSourceDesc !== null && liveSourceDesc !== scanSourceDesc;

  const chips: { id: ChipFilter; label: string; count: number }[] = [
    { id: "all", label: "All", count: counts.all },
    { id: "live", label: "Live", count: counts.live },
    { id: "deleted", label: "Deleted", count: counts.deleted },
    { id: "unverified", label: "Unverified", count: counts.unverified },
  ];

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
          <button type="button" className="primary" onClick={() => onNavigate("Scan")}>
            Go to Scan
          </button>
        </>
      ) : (
        <>
          <p className="row">
            <span className="pill">{scanCtx.result.filesystem}</span>
            <span className="pill pill-live">LIVE {counts.live}</span>
            <span className="pill pill-deleted">DELETED {counts.deleted}</span>
            <span className="pill pill-unverified">UNVERIFIED {counts.unverified}</span>
            <span className="mono" style={{ color: "var(--muted)" }}>
              {scanCtx.selection.kind === "device"
                ? `device ${scanCtx.selection.deviceId}`
                : scanCtx.selection.imagePath}
            </span>
          </p>
          {sourceMismatch && (
            <p className="warn-note">
              Current source selection (<span className="mono">{liveSourceDesc}</span>) differs
              from the scanned source (<span className="mono">{scanSourceDesc}</span>). Recovery
              below still uses the scanned source; the session drawer uses the current selection.
            </p>
          )}

          <div className="filters" role="group" aria-label="Result filters">
            <input
              type="text"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search path or name…"
              size={30}
            />
            {chips.map((c) => (
              <button
                key={c.id}
                type="button"
                className={chip === c.id ? "chip active" : "chip"}
                aria-pressed={chip === c.id}
                onClick={() => setChip(c.id)}
              >
                {c.label} <span className="count">{c.count}</span>
              </button>
            ))}
            <button type="button" className="ghost" onClick={() => setChecked(new Set())}>
              Clear selection
            </button>
          </div>
          <p>
            Showing <span className="mono">{filtered.length}</span> of{" "}
            <span className="mono">{entries.length}</span> entries
            {selectedCount > 0 ? ` — ${selectedCount} selected` : ""}
          </p>

          {filtered.length === 0 ? (
            <p className="empty-state">No entries match the current search/filter.</p>
          ) : (
            <div className="table-wrap tall">
              <table className="device-table results-table">
                <thead>
                  <tr>
                    <th>
                      <input
                        type="checkbox"
                        checked={allShownChecked}
                        onChange={(ev) => toggleSelectAllShown(ev.target.checked)}
                        aria-label="Select all shown"
                      />
                    </th>
                    <th>Name</th>
                    <th>Path</th>
                    <th>Size</th>
                    <th>Status</th>
                    <th>Confidence</th>
                    <th>First cluster</th>
                    <th>Preview</th>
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
                      <td className="path-cell mono">{e.path}</td>
                      <td className="size-cell mono">{formatBytes(e.sizeBytes)}</td>
                      <td>
                        {e.deleted ? (
                          <span className="pill pill-deleted">DELETED</span>
                        ) : (
                          <span className="pill pill-live">LIVE</span>
                        )}
                      </td>
                      <td>
                        {e.confidence === "Live" ? (
                          <span className="pill pill-live">LIVE</span>
                        ) : (
                          <>
                            <span className="pill pill-unverified">UNVERIFIED</span>{" "}
                            <span className="mono" style={{ color: "var(--muted)" }}>
                              {e.confidence}
                            </span>
                          </>
                        )}
                      </td>
                      <td className="cluster-cell mono">{e.firstCluster}</td>
                      <td>
                        <button
                          type="button"
                          disabled={anyBusy}
                          onClick={() => void runPreview(e)}
                        >
                          Preview
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          <p className="warn-note">
            The backend does not expose per-entry encrypted/compressed flags: encrypted NTFS
            data is refused at recovery time and compressed (LZNT1) data is decompressed by
            the engine. Deleted and carved entries are unverified guesses.
          </p>

          <div className="action-bar">
            <p className="panel-title" style={{ marginBottom: 8 }}>
              Recovery — destination must exist; outputs are created new and refused on source collision
            </p>
            <div className="action-bar-row">
              <input
                type="text"
                className="mono"
                value={destFolder}
                onChange={(e) => setDestFolder(e.target.value)}
                placeholder="Destination folder path"
              />
              <label>
                <input
                  type="checkbox"
                  checked={reportEnabled}
                  onChange={(e) => setReportEnabled(e.target.checked)}
                />{" "}
                Recovery report
              </label>
              <button
                type="button"
                className="primary"
                onClick={recoverSelected}
                disabled={anyBusy || selectedCount === 0 || !destFolder.trim()}
              >
                Recover Selected ({selectedCount})
              </button>
              <button
                type="button"
                onClick={recoverAllShown}
                disabled={anyBusy || filtered.length === 0 || !destFolder.trim()}
              >
                Recover All ({filtered.length})
              </button>
              {busy && (
                <button type="button" className="danger" onClick={() => void cancel()}>
                  Cancel current
                </button>
              )}
            </div>
            {prefs.defaultDestFolder && destFolder !== prefs.defaultDestFolder && (
              <div className="row mt">
                <button type="button" onClick={() => setDestFolder(prefs.defaultDestFolder)}>
                  Use default destination folder
                </button>
              </div>
            )}
            {destFolder.trim() ? (
              <p className="mt" style={{ color: "var(--muted)", marginBottom: 0 }}>
                Destination folder must already exist; outputs are new files and the backend
                checks free space before recovery.
              </p>
            ) : (
              <p className="warn-note mt">
                Enter a destination folder that already exists — outputs are new files and the
                backend checks free space before recovery.
              </p>
            )}
            {reportEnabled && (
              <div className="action-bar-row mt">
                <input
                  type="text"
                  className="mono"
                  value={reportPath}
                  onChange={(e) => setReportPath(e.target.value)}
                  placeholder={
                    destFolder.trim()
                      ? joinPath(destFolder, "mdrs-recovery-report.txt")
                      : "Report file path (appended)"
                  }
                />
              </div>
            )}
            <p className="mt" style={{ color: "var(--muted)", marginBottom: 0 }}>
              Per-file SHA-256 is recorded in the recovery report; the recover result itself
              returns only size, output name and confidence.
            </p>
            {busy && (
              <p className="mt" aria-live="polite">
                {busyLabel}
                {progress
                  ? ` — ${progress.stage} ${progress.done}${progress.total > 0 ? ` / ${progress.total}` : ""}`
                  : ""}
              </p>
            )}
            <AccessDeniedGuidance
              error={opLog.find((l) => !l.ok && isAccessDeniedError(l.message))?.message ?? null}
              onSwitchToImage={() => sourceProps.onKindChange("image")}
              onOpenHelp={() => onNavigate("Help")}
            />
            {opLog.length > 0 && (
              <ul className="op-log">
                {opLog.map((l, idx) => (
                  <li key={idx} className={l.ok ? "ok-path" : "error"}>
                    {l.path}: {l.message}
                  </li>
                ))}
              </ul>
            )}
          </div>
        </>
      )}

      <div className="drawer">
        <button
          type="button"
          className="drawer-head"
          aria-expanded={sessionOpen}
          onClick={() => setSessionOpen((o) => !o)}
        >
          <span>{sessionOpen ? "▾" : "▸"}</span> Session save / load &amp; recover from session
        </button>
        {sessionOpen && (
          <div className="drawer-body">
            {!isTauri ? (
              <p className="empty-state">Sessions require the desktop app engine.</p>
            ) : (
              <>
                <span className="field-label">Session file</span>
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
                <p className="row">
                  <button type="button" onClick={() => void loadSummary()} disabled={sessionBusy || !sessionPath.trim()}>
                    Show session info
                  </button>
                  <button
                    type="button"
                    onClick={() => void saveSession()}
                    disabled={sessionBusy || !sessionPath.trim() || !sessionSourceReady}
                  >
                    Save session for selected source (rescans read-only)
                  </button>
                  {sessionBusy && (
                    <button type="button" className="danger" onClick={() => void cancel()}>
                      Cancel
                    </button>
                  )}
                </p>
                {sessionError && <p className="error">Error: {sessionError}</p>}
                <AccessDeniedGuidance
                  error={sessionError}
                  onSwitchToImage={() => sourceProps.onKindChange("image")}
                  onOpenHelp={() => onNavigate("Help")}
                />
                {sessionBusy && progress && (
                  <p aria-live="polite">
                    {progress.stage}: {progress.done}
                    {progress.total > 0 ? ` / ${progress.total}` : ""}
                  </p>
                )}
                {savedSession && (
                  <p>
                    Saved {savedSession.entryCount} entries ({savedSession.filesystem}, source{" "}
                    {formatBytes(savedSession.sourceSize)}) to{" "}
                    <span className="mono">{savedSession.sessionName}</span>.
                  </p>
                )}
                {info && (
                  <p>
                    <span className="pill">INFO — SOURCE NOT VERIFIED</span>{" "}
                    {info.filesystem}, source size {formatBytes(info.sourceSize)},{" "}
                    {info.entryCount} entries (live {info.live}, best-effort {info.bestEffort},
                    carved {info.carved}, deleted {info.deleted}).
                  </p>
                )}
                <span className="field-label">Source to verify against</span>
                <SourcePicker
                  idPrefix="results-session"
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
                  disabled={sessionBusy || !sessionPath.trim() || !sessionSourceReady}
                >
                  {sessionBusy ? "Working…" : "Load & verify session"}
                </button>
                {verified && (
                  <p>
                    {verified.verified ? (
                      <span className="pill pill-verified">verify_source PASS</span>
                    ) : (
                      <span className="pill pill-unverified">NOT VERIFIED</span>
                    )}{" "}
                    {verified.entryCount} entries ({verified.filesystem}, live {verified.live},
                    best-effort {verified.bestEffort}, carved {verified.carved},
                    deleted {verified.deleted}).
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
                        className="mono"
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
                        className="mono"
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
                          className="mono"
                          value={sessReportPath}
                          onChange={(e) => setSessReportPath(e.target.value)}
                          placeholder="Report file path (appended)"
                          size={44}
                        />
                      )}
                    </p>
                    <button
                      type="button"
                      className="primary"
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
                        <span className="mono">{sessRecoverResult.outputName}</span> (
                        {sessRecoverResult.filesystem}, {sessRecoverResult.confidence}
                        {sessRecoverResult.confidence.toLowerCase() === "live" ? "" : " — UNVERIFIED"})
                      </p>
                    )}
                  </>
                )}
              </>
            )}
          </div>
        )}
      </div>
      {previewTitle && (
        <PreviewModal
          title={previewTitle}
          unverified={false}
          loading={previewLoading}
          error={previewError}
          result={previewResult}
          onClose={() => setPreviewTitle(null)}
          onSwitchToImage={() => sourceProps.onKindChange("image")}
          onOpenHelp={() => onNavigate("Help")}
        />
      )}
    </section>
  );
}
