# DevSweep --- AGENTS.md

## Mission

Build a real, lightweight, offline Windows disk analyzer and storage cleaner for everyone, with advanced developer cleanup. Prioritize recovering disk space quickly, not just displaying statistics. Windows first; isolate platform-specific code for future Linux/macOS support. No accounts, cloud services, telemetry or AI API required.

## Stack

Tauri 2, Rust, React, TypeScript, Vite, Tailwind CSS, shadcn/ui, Zustand, TanStack Table/Virtual, D3 treemap, Lucide and SQLite (when persistence is needed). Consider windows, jwalk, rayon, serde, rusqlite, trash, blake3 and sysinfo crates as appropriate; verify compatibility before adding them. Do not use Electron or a separate web server in production.

## First-run instructions

-   Inspect the repository, OS, free disk space, Node/npm, rustc, cargo, MSVC C++ build tools and WebView2. Rust has been downloaded but its installation is not yet verified.
-   The owner previously reported less than 15 GB free. Avoid large unnecessary downloads, duplicate build caches and premature dependencies. Report missing prerequisites and ask before large installations or system changes.
-   Initialize Tauri in the existing repository if empty. Preserve existing files and work.
-   Create PLAN.md with acceptance criteria, PROGRESS.md with verified progress and README.md with setup/build instructions.
-   Implement Phase 1 immediately, not merely a plan or mockup. Work through later phases on subsequent requests. Read these instructions and progress each session.

## Product requirements

### Disk scanning and exploration

Detect drives, capacity, used/free space and filesystem type. Scan a drive or selected directory using cancellable parallel traversal; report progress, elapsed time, scanned entries and permission errors. Add native NTFS MFT enumeration with appropriate elevation and fallback; benchmark rather than promise scan times. Reconstruct directory relationships correctly. Distinguish logical and allocated size; account for hard links, sparse/compressed files, inaccessible paths and reparse points. Do not follow junctions or symlinks by default. Keep large indexes in Rust and expose paginated results, not millions of IPC records. Support folder aggregation, sortable virtualized tables, search, file type/size/age filters, treemap, largest files, opening locations and multi-selection.

### General cleanup (first-class feature)

Detect verified temporary files, crash dumps, thumbnails, browser and application caches, messaging caches (not chats or offline personal media), gaming shader caches, old installers, archives, ISO files, downloads, large videos/photos/audio, forgotten files, Recycle Bin contents and installed applications. Use supported Windows mechanisms for system/update cleanup; never manually remove protected Windows components. Personal files and downloads always require review. Launch registered application uninstallers rather than deleting installation directories. Distinguish installed-size estimates from measured storage.

### Developer cleanup

Use extensible declarative detection rules with project context and trusted backend cleanup adapters. Support: - JavaScript/TypeScript: package.json, lockfiles, node_modules, npm/Yarn/pnpm caches, Next/Nuxt/Angular/Vite build caches. - PHP/Laravel: composer.json, vendor, Composer cache, compiled views and logs (review logs). - Python/AI: pyproject.toml, requirements.txt, virtual environments, pip/Conda caches, PyTorch/Hugging Face caches. - Java/Kotlin: Maven, Gradle, build outputs; Android SDKs and emulator images via supported tools. - Flutter/Dart: pubspec.yaml, pub cache, .dart_tool, generated builds. - .NET/C#: project files, bin/obj, NuGet caches. - Rust: Cargo.toml, target, Cargo caches; Go: go.mod, module/build caches. - C/C++: CMake, Conan, vcpkg; Ruby: Gemfile, Bundler caches. - Unity/Unreal: verified generated assets, intermediate files and caches. - Docker/WSL, VMware/VirtualBox: inspect managed storage; never routinely delete virtual disks or volumes. Use supported management commands with explicit review. - Local AI: Ollama, LM Studio and model/dataset caches; review before removing expensive downloads. - Future macOS support: SwiftPM, Xcode DerivedData and simulators. Do not assume a directory is disposable based on its name alone. Detect nested projects and shared caches. Show project size, dependencies, generated artifacts and approximate activity (label modification dates accurately). Provide restoration commands only when prerequisites are verified; do not execute them automatically.

### Cleanup experience

Dashboard, Disk Explorer, Quick Cleanup, Developer Cleanup, Projects, Large Files, Duplicates, Applications, Cleanup History and Settings. Offer Quick Clean (verified low-risk caches), Deep Clean, Emergency Clean (largest low-risk opportunities first), Developer Clean, Large File Hunter and Duplicate Cleaner. Each candidate includes path, category, size, estimated reclaimable bytes, risk, rationale, consequences and restoration instructions where applicable. Deduplicate overlapping selections. Show preview and confirmation, progress, errors and actual free-space change. Support cancellation where feasible.

### Duplicate detection

Group by size, hash with BLAKE3 and verify content before presenting candidates. Exclude hard links from reclaim estimates. Never automatically select all copies or delete duplicates. Preserve at least one copy in duplicate cleanup.

## Non-negotiable safety

-   No automatic deletion or destructive action without explicit user confirmation. No destructive tests outside isolated temporary fixtures.
-   Default to Recycle Bin where supported; explain that this does not immediately free space. Permanent deletion requires separate explicit confirmation; never silently fall back to it. Emptying Recycle Bin requires explicit review/confirmation.
-   Protect critical OS paths, drive roots, source code, .git, .env, credentials, databases, application installations and user data from automated cleanup. Check descendants as well as selected roots.
-   Revalidate identity, volume, canonical paths and reparse-point status immediately before deletion; mitigate TOCTOU races using native handles where feasible. Reject stale or ambiguous candidates. Never trust arbitrary frontend paths or commands.
-   Use least privilege; elevate only specific necessary operations. Do not disable security restrictions. Handle locked files, permissions and partial failures safely.
-   Rules are declarative; no arbitrary shell commands from rules or user-controlled strings. Native adapters use fixed executable/argument validation and explicit confirmation.
-   Record per-item success/failure and actual free-space measurements; do not claim recoverability or reclaimed bytes without evidence.

## Architecture and UI

Separate Rust modules: scanner, ntfs, filesystem, detectors, rules, cleanup, safety, duplicates, applications, database, commands, platform. Use typed Tauri IPC, bounded progress events, cancellation and background workers. Keep filesystem authority in Rust. Use least-privilege Tauri capabilities. Build a polished accessible light/dark UI with responsive layouts, keyboard navigation, loading/empty/error states and no production mock data. Make the largest recoverable opportunities immediately visible. Persist only necessary local settings/history; avoid logging sensitive file contents.

## Implementation roadmap

1.  **Core scanner:** initialize project, drive detection, standard parallel scan, cancellation, folder aggregation, largest files and functional dashboard. Acceptance: real fixture scans produce correct totals, permission errors are reported, UI remains responsive, build and tests pass.
2.  **Explorer and deletion:** virtualized hierarchy, filters, multi-select, preview, safety validation, Recycle Bin and separately confirmed permanent deletion. Acceptance: fixture-only deletion tests, protected paths rejected, stale/reparse targets rejected, results reported accurately.
3.  **General cleanup:** verified cache/temp detection, large files, downloads and emergency mode. Acceptance: real rules distinguish caches from personal data; no unconfirmed deletion; estimates avoid overlapping selections.
4.  **Developer cleanup:** manifest detection, ecosystem rules and trusted managed-tool adapters. Acceptance: fixtures for supported ecosystems, recovery guidance and conservative risk classification.
5.  **Performance:** NTFS MFT scanner, standard fallback, treemap, memory optimization and benchmarks. Acceptance: compare totals with standard scanner on controlled fixtures; document discrepancies, privileges and measured speed.
6.  **Advanced tools:** duplicate detection, app manager, history, settings. Acceptance: verified duplicate groups, no hard-link double counting, supported uninstall workflow and accurate history.
7.  **Release:** security review, integration tests, performance benchmarks, Windows executable and installer, GitHub CI/release workflow and documentation. Acceptance: verified build artifacts, documented limitations and reproducible build steps.

## Engineering workflow

After each phase run cargo fmt/check/clippy/test and frontend lint/typecheck/tests/build as applicable. Fix failures or document blockers. Keep changes scoped, avoid unnecessary dependencies, and never modify unrelated host files. Update PLAN.md and PROGRESS.md with actual results, commands, remaining work and decisions. Do not claim a feature works without verification. Performance goals (not guarantees): small installer, low idle RAM, millions of entries, seconds-level NTFS scans where hardware permits. Prefer MIT licensing subject to owner approval.

## Start now

Inspect the environment and implement Phase 1. Stop after verifying its acceptance criteria and report completed work, test results, blockers and next steps. Do not install large prerequisites or clean the host disk without permission.
