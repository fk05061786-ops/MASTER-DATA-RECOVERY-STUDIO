export const SCREENS = ["Dashboard", "Drives", "Scan", "Image", "Carve", "Results", "Settings"] as const;
export type Screen = (typeof SCREENS)[number];

interface SidebarProps {
  current: Screen;
  onNavigate: (screen: Screen) => void;
}

export function Sidebar({ current, onNavigate }: SidebarProps) {
  return (
    <nav className="sidebar" aria-label="Main navigation">
      <div className="brand">MASTER DATA RECOVERY STUDIO</div>
      <ul>
        {SCREENS.map((screen) => (
          <li key={screen}>
            <button
              type="button"
              className={screen === current ? "nav-item active" : "nav-item"}
              aria-current={screen === current ? "page" : undefined}
              onClick={() => onNavigate(screen)}
            >
              {screen}
            </button>
          </li>
        ))}
      </ul>
    </nav>
  );
}
