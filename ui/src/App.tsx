import { useState } from "react";
import { SafetyBanner } from "./components/SafetyBanner";
import { Sidebar, type Screen } from "./components/Sidebar";
import { Dashboard } from "./screens/Dashboard";
import { Drives } from "./screens/Drives";
import { Results } from "./screens/Results";
import { Scan } from "./screens/Scan";
import { Image } from "./screens/Image";
import { Carve } from "./screens/Carve";
import { Settings } from "./screens/Settings";
import type { ScanResultInfo, SourceKind, SourceSelection } from "./types";

/** The last completed scan, handed from Scan to Results. */
export interface ScanContext {
  selection: SourceSelection;
  result: ScanResultInfo;
}

export function App() {
  const [screen, setScreen] = useState<Screen>("Dashboard");
  // Shared source selection: picking a device/image on one screen
  // carries over to the others.
  const [sourceKind, setSourceKind] = useState<SourceKind>("device");
  const [deviceId, setDeviceId] = useState("");
  const [imagePath, setImagePath] = useState("");
  const [scanCtx, setScanCtx] = useState<ScanContext | null>(null);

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

  return (
    <div className="app">
      <Sidebar current={screen} onNavigate={setScreen} />
      <main className="content">
        <SafetyBanner />
        {screen === "Dashboard" && (
          <Dashboard onNavigate={setScreen} sourceProps={sourceProps} />
        )}
        {screen === "Drives" && <Drives sourceProps={sourceProps} />}
        {screen === "Scan" && (
          <Scan sourceProps={sourceProps} onScanComplete={handleScanComplete} />
        )}
        {screen === "Image" && <Image sourceProps={sourceProps} />}
        {screen === "Carve" && <Carve sourceProps={sourceProps} />}
        {screen === "Results" && (
          <Results sourceProps={sourceProps} scanCtx={scanCtx} onNavigate={setScreen} />
        )}
        {screen === "Settings" && <Settings />}
      </main>
    </div>
  );
}
