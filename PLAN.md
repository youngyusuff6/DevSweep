# DevSweep plan

## Phase 1: core scanner

- [x] Initialize a Tauri 2, Rust, React and TypeScript application in this repository.
- [x] Enumerate Windows fixed and removable drives with filesystem, total and free bytes.
- [x] Scan a selected directory with bounded parallel workers and cancellation.
- [x] Aggregate logical file sizes into ancestor folders; report file, folder and access error counts.
- [x] Expose bounded largest-file and largest-folder lists rather than every scanned path.
- [x] Provide a functional dashboard with drive selection, path entry, progress polling, cancellation, results and error states.
- [x] Use the provided DevSweep logo in the UI and Windows icon.
- [x] Verify scanner and Windows drive discovery with standalone tests.
- [x] Replace per-file aggregation with directory batches and buffered Windows enumeration.
- [x] Add bounded Quick Scan for known caches and manifest-verified project artifacts, with risk and consequence details.
- [x] Add paged folder browsing for Full Scan and hide the Windows extended path prefix in display strings.
- [x] Add reviewed Recycle Bin cleanup for fully measured verified candidates with identity and protected descendant checks.
- [x] Verify one isolated fixture reaches the Windows Recycle Bin; keep the destructive fixture test opt-in.
- [x] Report measured free space before and after each Recycle Bin move, without calling logical size reclaimed space.
- [x] Add individual-file permanent cleanup with separate confirmation, handle revalidation and fixture-only verification.
- [ ] Add cleanup history, multiple selection and cancellation for long operations.
- [x] Verify offline Cargo check, strict Clippy and Cargo unit tests.
- [ ] Verify a complete Tauri build and Windows installer.
- [ ] Verify frontend typecheck, lint and build when Node/npm are available.
- [ ] Run the desktop app on Windows and verify real drive scans and permission errors in the UI.

Phase 1 scanning and initial reviewed cleanup are implemented. Desktop and frontend acceptance checks remain open. Do not describe this as release-ready until the unchecked items pass.

## Later phases

2. Explorer and deletion: paginated hierarchy, filters, preview, identity validation, Recycle Bin and separate permanent-deletion confirmation.
3. General cleanup: verified cache rules, reviewed personal files, overlapping estimate deduplication.
4. Developer cleanup: manifest-based project detection and fixed trusted adapters.
5. Performance: NTFS MFT path, fallback and measured benchmarks.
6. Advanced tools: duplicates, application management, history and settings.
7. Release: security review, installer and CI with reproducible build steps.

## Decisions

- Scanning is read-only. Reviewed cleanup is exposed through separate native commands; direct permanent deletion is limited to individual verified files from a completed Full Scan.
- No NTFS scan-time claims are made without benchmarks.
- Logical sizes currently count hard-linked paths separately. Allocated size, sparse/compressed accounting and hard-link identity are later work.
- Reparse points are skipped during traversal, including junctions and symbolic links. They are not followed by default.
- Scans return at most 20 files, 12 folders and 8 error samples to the frontend. The full folder aggregation remains in Rust during the scan.
- No packages or toolchains were installed because the machine had about 4.3 GB free at inspection.
- The public GitHub repository content is prepared. This sandbox denies writes inside `.git`, and GitHub is not connected, so the initial commit and online repository remain open.
