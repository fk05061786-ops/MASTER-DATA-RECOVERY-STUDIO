export function Help() {
  return (
    <section>
      <h1>Help &amp; Limitations</h1>
      <p className="section-intro">
        How this read-only recovery studio works, what it refuses to do, and why some deleted
        files cannot be recovered at all.
      </p>

      <div className="panel">
        <p className="panel-title">Read-only safety model</p>
        <ul className="safety-list">
          <li>
            <strong>Sources are never written:</strong> drives and disk images are opened
            read-only. There is no write path to a source anywhere in the backend.
          </li>
          <li>
            <strong>Destinations are separate new files:</strong> recovered files, images and
            carved extracts are created new and refused if they would collide with, or sit on,
            the source. Reports are appended atomically; sessions are saved atomically.
          </li>
          <li>
            <strong>Free-space precheck:</strong> before writing, the backend checks the
            destination volume. If available space is provably less than the file/image needs,
            it refuses before creating anything. If the space cannot be determined, it does not
            block — the write itself still fails safely if the disk fills.
          </li>
          <li>
            <strong>Bounded preview:</strong> previews read at most the first 256 KiB into
            memory — no temp files are written anywhere. Encrypted entries are refused.
          </li>
        </ul>
      </div>

      <div className="panel">
        <p className="panel-title">Why deleted files may not come back</p>
        <ul className="safety-list">
          <li>
            <strong>SSD TRIM:</strong> when Windows deletes a file on an SSD it usually issues
            TRIM, telling the drive the blocks are free. The data is then discarded by the drive
            itself — often within seconds. Deleted recovery from a trimmed SSD is frequently
            impossible; imaging the drive promptly and working from the image is the best
            strategy.
          </li>
          <li>
            <strong>Overwritten sectors:</strong> any new file written after deletion may reuse
            the freed clusters. Once overwritten, the original bytes are gone.
          </li>
          <li>
            <strong>Deleted and carved results are unverified guesses:</strong> folder entries
            may be stale, clusters may be partly reused, and signature carving cannot prove a
            hit is a complete, correct file. Treat every such output as untrusted until you
            open and check it.
          </li>
          <li>
            <strong>Recovery is never guaranteed</strong> (TRIM, overwrite, encryption,
            fragmentation, damage).
          </li>
        </ul>
      </div>

      <div className="panel">
        <p className="panel-title">Encryption &amp; BitLocker — refused, never bypassed</p>
        <ul className="safety-list">
          <li>
            Encrypted NTFS files are <strong>refused</strong> by the engine, and volumes locked
            by BitLocker cannot be read as filesystems at all. This app never attempts to
            bypass encryption.
          </li>
          <li>
            If you have legitimate access, unlock/unlock the volume in Windows first (for
            example, mount it normally), then image it with this app and work from the image.
          </li>
        </ul>
      </div>

      <div className="panel">
        <p className="panel-title">Windows Administrator elevation &amp; physical drives</p>
        <ul className="safety-list">
          <li>
            <strong>Listing</strong> drives works without elevation (a query-only handle): USB
            sticks and disks appear in the dropdowns even in a normal, non-elevated launch.
          </li>
          <li>
            <strong>Scanning a physical drive</strong> (including USB) requires reading raw
            sectors, which Windows denies to non-elevated processes. Restart the app{" "}
            <strong>as Administrator</strong> to scan a physical drive. The same applies to
            imaging and carving a physical drive.
          </li>
          <li>
            <strong>Image files always work:</strong> a <code>.img</code> / <code>.dd</code> /{" "}
            <code>.raw</code> file needs no elevation on any screen — it is a regular file
            opened read-only. When in doubt, image first (elevated), then work from the image.
          </li>
        </ul>
      </div>
    </section>
  );
}
