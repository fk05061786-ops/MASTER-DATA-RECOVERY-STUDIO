export function SafetyBanner() {
  return (
    <div className="safety-banner" role="note">
      Source drives are opened read-only. Recovery is never guaranteed (SSD TRIM,
      overwrite, encryption, damage).
    </div>
  );
}
