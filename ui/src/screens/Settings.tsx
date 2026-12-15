import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { errorText, inTauri } from "../hooks/useDevices";
import { loadPrefs, savePrefs, type Theme } from "../lib/prefs";
import { APP_VERSION, type DeviceInfo } from "../types";

/** Commands registered in `src-tauri/src/lib.rs` (`generate_handler!`). */
const BACKEND_COMMANDS = [
  "list_devices",
  "scan",
  "recover",
  "cancel",
  "create_image",
  "carve",
  "extract_carve",
  "session_info",
  "save_session",
  "load_session",
  "recover_from_session",
  "preview_entry",
  "preview_bytes",
];

interface SettingsProps {
  theme: Theme;
  onThemeChange: (theme: Theme) => void;
}

export function Settings({ theme, onThemeChange }: SettingsProps) {
  const [engineStatus, setEngineStatus] = useState<string>("checking…");
  const [engineOk, setEngineOk] = useState<boolean | null>(null);
  const [destFolder, setDestFolder] = useState(() => loadPrefs().defaultDestFolder);
  const [reportByDefault, setReportByDefault] = useState(() => loadPrefs().reportByDefault);
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    if (!inTauri()) {
      setEngineStatus("not connected (browser preview — run in the desktop app)");
      setEngineOk(false);
      return;
    }
    let mounted = true;
    (async () => {
      try {
        const devices = await invoke<DeviceInfo[]>("list_devices");
        if (mounted) {
          setEngineStatus(
            devices.length === 0
              ? "reachable — read-only discovery returned 0 device(s); no device was opened — on Windows a non-elevated launch may hide physical drives; image files always work."
              : `reachable — read-only discovery returned ${devices.length} device(s); no device was opened`,
          );
          setEngineOk(true);
        }
      } catch (e) {
        if (mounted) {
          setEngineStatus(`probe failed: ${errorText(e)}`);
          setEngineOk(false);
        }
      }
    })();
    return () => {
      mounted = false;
    };
  }, []);

  function onSave() {
    savePrefs({ defaultDestFolder: destFolder.trim(), reportByDefault, theme });
    setSaved(true);
  }

  return (
    <section>
      <h1>Settings</h1>
      <p className="section-intro">
        App and engine information, the read-only safety model, and your default
        export/report preferences.
      </p>

      <div className="split">
        <div className="panel">
          <p className="panel-title">App &amp; engine</p>
          <div className="kv" style={{ marginBottom: 12 }}>
            <span className="k">Application</span>
            <span className="v">
              MASTER DATA RECOVERY STUDIO — UI v{APP_VERSION}
              <span className="pill" style={{ marginLeft: 8 }}>
                DEVELOPMENT · UNSIGNED
              </span>
            </span>
          </div>
          <div className="kv" style={{ marginBottom: 12 }}>
            <span className="k">Engine status</span>
            <span className="v">
              {engineOk === true && <span className="pill pill-verified">CONNECTED</span>}{" "}
              {engineOk === false && <span className="pill pill-deleted">OFFLINE</span>}{" "}
              {engineOk === null && <span className="pill">CHECKING…</span>}{" "}
              {engineStatus}
            </span>
          </div>
          <div className="kv">
            <span className="k">Backend commands (Tauri invoke)</span>
            <span className="v mono" style={{ wordBreak: "break-all" }}>
              {BACKEND_COMMANDS.join(" · ")}
            </span>
          </div>
          <p style={{ color: "var(--muted)" }}>
            The UI talks to the engine only via Tauri <code>invoke</code>; paths are entered as
            text because this backend has no native file-dialog command. The backend
            re-validates every path (new file, parent must exist, no source collision).
          </p>
        </div>

        <div className="panel">
          <p className="panel-title">Read-only safety enforcement</p>
          <ul className="safety-list">
            <li>All sources (devices and image files) are opened <strong>read-only</strong> by the backend.</li>
            <li>
              Recovered files, images and maps are created new (<code>create_new</code>) and
              refused if they would collide with the source; reports are appended atomically and
              sessions saved atomically (replacing a prior session file at the same path) — but
              never onto the source.
            </li>
            <li>
              Sessions are refused unless <code>verify_source</code> matches the selected source
              (size + first-1MiB hash), for both load and recover-from-session.
            </li>
            <li>Encrypted NTFS data is refused; LZNT1 decompression is bounds-checked.</li>
            <li>
              Before writing, the backend checks destination free space and refuses when it is
              provably insufficient; previews are bounded to 256 KiB in memory (no temp files).
            </li>
            <li>Long operations stream <code>progress</code> events and support <code>cancel</code>.</li>
          </ul>

          <h3>Default preferences</h3>
          <span className="field-label">Theme</span>
          <p className="row" style={{ marginTop: 0 }}>
            <label>
              <input
                type="radio"
                name="mdrs-theme"
                checked={theme === "dark"}
                onChange={() => {
                  onThemeChange("dark");
                  setSaved(false);
                }}
              />{" "}
              Dark
            </label>
            <label>
              <input
                type="radio"
                name="mdrs-theme"
                checked={theme === "light"}
                onChange={() => {
                  onThemeChange("light");
                  setSaved(false);
                }}
              />{" "}
              Light
            </label>
          </p>
          <span className="field-label">Default destination folder</span>
          <input
            type="text"
            className="mono"
            value={destFolder}
            onChange={(e) => {
              setDestFolder(e.target.value);
              setSaved(false);
            }}
            placeholder="Used on Results and Carve"
            size={52}
          />
          <p>
            <label>
              <input
                type="checkbox"
                checked={reportByDefault}
                onChange={(e) => {
                  setReportByDefault(e.target.checked);
                  setSaved(false);
                }}
              />{" "}
              Write a recovery report by default (includes per-file SHA-256)
            </label>
          </p>
          <button type="button" className="primary" onClick={onSave}>
            Save preferences
          </button>
          {saved && <p className="mono" style={{ color: "var(--emerald)" }}>Preferences saved (localStorage).</p>}
        </div>
      </div>
    </section>
  );
}
