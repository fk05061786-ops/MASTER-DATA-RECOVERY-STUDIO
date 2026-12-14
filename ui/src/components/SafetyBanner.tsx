export function SafetyBanner() {
  return (
    <div className="safety-banner" role="note">
      <strong>Read-only protection on.</strong> Source drives are opened read-only and never
      written. Recovery is never guaranteed (SSD TRIM, overwrite, encryption, damage).
    </div>
  );
}
