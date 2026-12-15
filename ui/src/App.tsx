import { useEffect, useState } from "react";
import { SafetyBanner } from "./components/SafetyBanner";
import { Sidebar, type Screen } from "./components/Sidebar";
import { describeSource } from "./components/SourcePicker";
import { Dashboard } from "./screens/Dashboard";
import { Drives } from "./screens/Drives";
import { Results } from "./screens/Results";
import { Scan } from "./screens/Scan";
import { Image } from "./screens/Image";
import { Carve } from "./screens/Carve";
import { Settings } from "./screens/Settings";
import { Help } from "./screens/Help";
import { inTauri, useDevices } from "./hooks/useDevices";
import { loadPrefs, savePrefs, type Theme } from "./lib/prefs";
import type { ScanResultInfo, SourceKind, SourceSelection } from "./types";

/** The last completed scan, handed from Scan to Results. */
export interface ScanContext {
  selection: SourceSelection;
  result: ScanResultInfo;
}

function LockIcon() {
  return (
    <svg
      width="12"
      height="12"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.2"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <rect x="4" y="10.5" width="16" height="10" rx="2" />
      <path d="M8 10.5V7a4 4 0 0 1 8 0v3.5" />
    </svg>
  );
}

export function App() {
  const [screen, setScreen] = useState<Screen>("Dashboard");
  // Shared source selection: picking a device/image on one screen
  // carries over to the others.
  const [sourceKind, setSourceKind] = useState<SourceKind>("device");
  const [deviceId, setDeviceId] = useState("");
  const [imagePath, setImagePath] = useState("");
  const [scanCtx, setScanCtx] = useState<ScanContext | null>(null);
  // Single shared device list for every screen (was fetched per-screen).
  const devicesState = useDevices();
  const refreshDevices = devicesState.refresh;

  // Re-list devices when entering the screens that pick a source drive, so
  // newly attached USB media appears without an app restart.
  useEffect(() => {
    if (screen === "Drives" || screen === "Scan") void refreshDevices();
  }, [screen, refreshDevices]);

  const [theme, setTheme] = useState<Theme>(() => loadPrefs().theme);
  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  function changeTheme(next: Theme) {
    setTheme(next);
    savePrefs({ ...loadPrefs(), theme: next });
  }

  const sourceProps = {
    kind: sourceKind,
    onKindChange: setSourceKind,
    deviceId,
    onDeviceChange: setDeviceId,
    imagePath,
    onImagePathChange: setImagePath,
  };

  function handleScanComplete(selection: SourceSelection, result: ScanResultInfo) {
    setScanCtx({ selection, result });
    setScreen("Results");
  }

  const connected = inTauri();

  return (
    <div className="app">
      <Sidebar current={screen} onNavigate={setScreen} />
      <main className="content">
        <header className="topbar">
          <div className="topbar-source">
            <span className="topbar-label">Source</span>
            <span className="mono topbar-path" title={describeSource(sourceKind, deviceId, imagePath)}>
              {describeSource(sourceKind, deviceId, imagePath)}
            </span>
            <span className="ro-badge">
              <LockIcon /> READ-ONLY PROTECTED
            </span>
          </div>
          <div className="topbar-actions">
            <span className="engine-status">
              <span className={connected ? "engine-dot on" : "engine-dot"} />
              {connected ? "Engine connected" : "Browser preview — engine offline"}
            </span>
            <button type="button" onClick={() => setScreen("Drives")}>
              Switch source
            </button>
            <button type="button" onClick={() => changeTheme(theme === "dark" ? "light" : "dark")}>
              {theme === "dark" ? "Light theme" : "Dark theme"}
            </button>
          </div>
        </header>
        <SafetyBanner />
        {screen === "Dashboard" && (
          <Dashboard onNavigate={setScreen} sourceProps={sourceProps} devicesState={devicesState} />
        )}
        {screen === "Drives" && <Drives sourceProps={sourceProps} devicesState={devicesState} />}
        {screen === "Scan" && (
          <Scan
            sourceProps={sourceProps}
            devicesState={devicesState}
            onScanComplete={handleScanComplete}
            onOpenHelp={() => setScreen("Help")}
          />
        )}
        {screen === "Image" && (
          <Image
            sourceProps={sourceProps}
            devicesState={devicesState}
            onOpenHelp={() => setScreen("Help")}
          />
        )}
        {screen === "Carve" && (
          <Carve
            sourceProps={sourceProps}
            devicesState={devicesState}
            onOpenHelp={() => setScreen("Help")}
          />
        )}
        {screen === "Results" && (
          <Results
            sourceProps={sourceProps}
            devicesState={devicesState}
            scanCtx={scanCtx}
            onNavigate={setScreen}
          />
        )}
        {screen === "Help" && <Help />}
        {screen === "Settings" && <Settings theme={theme} onThemeChange={changeTheme} />}
      </main>
    </div>
  );
}
