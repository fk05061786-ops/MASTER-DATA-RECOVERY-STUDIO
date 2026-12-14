import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { errorText, inTauri } from "../hooks/useDevices";
import { loadPrefs, savePrefs } from "../lib/prefs";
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
];

export function Settings() {
  const [engineStatus, setEngineStatus] = useState<string>("checking…");
  const [destFolder, setDestFolder] = useState(() => loadPrefs().defaultDestFolder);
  const [reportByDefault, setReportByDefault] = useState(() => loadPrefs().reportByDefault);
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    if (!inTauri()) {
      setEngineStatus("not connected (browser preview — run in the desktop app)");
      return;
    }
    let mounted = true;
    (async () => {
      try {
        const devices = await invoke<DeviceInfo[]>("list_devices");
        if (mounted) {
          setEngineStatus(
            `reachable — read-only discovery returned ${devices.length} device(s); no device was opened`,
          );
        }
      } catch (e) {
        if (mounted) setEngineStatus(`probe failed: ${errorText(e)}`);
      }
    })();
    return () => {
      mounted = false;
    };
  }, []);

  function onSave() {
    savePrefs({ defaultDestFolder: destFolder.trim(), reportByDefault });
    setSaved(true);
  }

  return (
    <section>
      <h1>Settings</h1>

      <h2>App &amp; engine</h2>
      <ul>
        <li>MASTER DATA RECOVERY STUDIO — UI version {APP_VERSION} (development build, unsigned).</li>
        <li>Engine status: {engineStatus}</li>
        <li>
          Backend commands: {BACKEND_COMMANDS.join(", ")}. The UI talks to the engine only via
          Tauri <code>invoke</code>; paths are entered as text because this backend has no
          native file-dialog command.
        </li>
      </ul>

      <h2>Read-only safety enforcement</h2>
      <ul>
        <li>All sources (devices and image files) are opened read-only by the backend.</li>
        <li>
          Outputs are created new (<code>create_new</code>) and refused if they would collide
          with the source — this covers recovered files, images, maps, reports and sessions.
        </li>
        <li>
          Sessions are refused unless <code>verify_source</code> matches the selected source
          (size + first-1MiB hash), for both load and recover-from-session.
        </li>
        <li>Encrypted NTFS data is refused; LZNT1 decompression is bounds-checked.</li>
        <li>Long operations stream <code>progress</code> events and support <code>cancel</code>.</li>
      </ul>

      <h2>Default preferences</h2>
      <p>
        <input
          type="text"
          value={destFolder}
          onChange={(e) => {
            setDestFolder(e.target.value);
            setSaved(false);
          }}
          placeholder="Default destination folder (used on Results and Carve)"
          size={52}
        />
      </p>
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
          Write a recovery report by default
        </label>
      </p>
      <button type="button" onClick={onSave}>
        Save preferences
      </button>
      {saved && <p>Preferences saved in this app (localStorage).</p>}
    </section>
  );
}
