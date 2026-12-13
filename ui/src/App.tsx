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

export function App() {
  const [screen, setScreen] = useState<Screen>("Dashboard");

  return (
    <div className="app">
      <Sidebar current={screen} onNavigate={setScreen} />
      <main className="content">
        <SafetyBanner />
        {screen === "Dashboard" && <Dashboard />}
        {screen === "Drives" && <Drives />}
        {screen === "Scan" && <Scan />}
        {screen === "Image" && <Image />}
        {screen === "Carve" && <Carve />}
        {screen === "Results" && <Results />}
        {screen === "Settings" && <Settings />}
      </main>
    </div>
  );
}
