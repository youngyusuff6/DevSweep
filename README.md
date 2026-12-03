# DevSweep

**An offline Windows disk analyzer and cleanup tool for developers.** DevSweep finds dependency folders, build output, package caches, and large files taking up your drive. It lets you review generated project files before moving them to the Recycle Bin. It is built with Tauri 2, Rust, React, and TypeScript. No account, cloud service, telemetry, or AI API is required.

Built by **[Abdulhameed Yusuff](https://github.com/youngyusuff6)**.

> **Project status:** Active development. The scanner and initial cleanup flows work in code and fixture tests; a packaged release and full desktop acceptance test are still pending. See the [roadmap](PLAN.md).

## What it does today

- Detects Windows drives and reports total and free space.
- **Quick Scan** looks for known caches and generated project folders verified by an adjacent manifest. It reports size, risk, consequences, and restoration guidance. Discovery is bounded; deeply nested projects may be missed.
- **Full Scan** traverses a selected drive or folder, reports progress and access errors, and lets you browse folders and files. A large drive can take several minutes.
- Moves eligible Quick Scan folders to the Windows Recycle Bin after a single native confirmation. File cleanup supports a reviewed Recycle Bin move or separately confirmed permanent deletion of one eligible file.
- Measures free space before and after cleanup. A Recycle Bin move usually does **not** free storage until the Bin is emptied elsewhere.

DevSweep never deletes anything during a scan. It skips junctions and symbolic links by default and rejects stale or protected cleanup targets. Permanent deletion bypasses the Recycle Bin; it is **not** secure erasure.

### Developer targets currently recognized

| Project context | Generated folder |
| --- | --- |
| `package.json` | `node_modules`, `.next` |
| `Cargo.toml` | `target` |
| `composer.json` | `vendor` |
| `pyproject.toml` or `requirements.txt` | `.venv` |

Quick Scan also checks known npm, pip, and Cargo download cache locations. It does not assume every folder with one of these names is disposable; project folders require the neighboring manifest. More ecosystems and managed cleanup adapters are on the roadmap.

## Download for Windows

**[Open DevSweep releases](https://github.com/youngyusuff6/DevSweep/releases)** to download a Windows installer once a release is published. There is no verified published installer yet; the link offers a download after the first release is built, tested, and published.

Release tags such as `v0.1.0` trigger the [Windows release workflow](.github/workflows/release.yml). It builds the app and attaches the NSIS installer to a **draft** GitHub release. After testing the installer, publish that draft to make the download available to everyone.

## Run from source

### Prerequisites

- Windows 10 or 11 with [WebView2](https://developer.microsoft.com/en-us/microsoft-edge/webview2/)
- Node.js and npm
- Rust stable **MSVC** toolchain
- Visual Studio C++ Build Tools and Windows SDK
- Several GB of free disk space for the first Rust build

Open a normal PowerShell window:

```powershell
git clone https://github.com/youngyusuff6/DevSweep.git
cd devsweep
npm.cmd ci
npm.cmd run tauri dev
```

If you already have this project folder, skip `git clone` and run the commands from that folder. The first launch compiles Rust dependencies and may take time. Later launches reuse the build cache.

**Use the DevSweep desktop window.** `npm.cmd run dev` starts only the Vite page; a regular browser tab cannot access the Rust scanner.

## Build a Windows installer

```powershell
npm.cmd ci
npm.cmd run typecheck
npm.cmd run lint
npm.cmd run build
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
npm.cmd run tauri build
```

The final command compiles the frontend and Rust application, then packages an NSIS installer. Look under `src-tauri/target/release/bundle/nsis/` for the installer and `src-tauri/target/release/` for the executable. The installer has not yet been verified in a release build.

To build a draft release on GitHub after the repository is pushed:

```powershell
git tag v0.1.0
git push origin v0.1.0
```

Wait for the **Windows release** action to finish, test the draft installer, then publish the draft release. The link in **Download for Windows** will show the published installer.

### How the build works

Vite builds the React interface into `dist/`. Tauri embeds that interface in a Rust executable and displays it with the system WebView2 runtime. The development command starts a local Vite server for hot reload; the packaged app has no separate web server.

## Cleanup safety and limits

Quick Scan identifies generated folders by location and project context, then checks their identity and descendants again before a move. Packaged assets such as images inside verified `node_modules` are allowed; sensitive files such as `.env`, credentials, databases, and reparse points block cleanup. Personal files require review. Full Scan file deletion requires a scan-issued file identity and a fresh native confirmation; permanent deletion additionally requires typing the exact filename in the app.

Sizes are logical file lengths, which may differ from allocated disk usage. Hard links, sparse files, and compression can affect storage estimates. NTFS MFT scanning, duplicate detection, application management, history, and a complete installer are planned but not complete.

## Repository layout

| Path | Purpose |
| --- | --- |
| `src/main.tsx` | React dashboard and cleanup controls |
| `src/style.css` | Interface styles |
| `src-tauri/src/scanner.rs` | Scan jobs, aggregation, and recommendations |
| `src-tauri/src/cleanup.rs` | Native cleanup and safety checks |
| `src-tauri/src/platform.rs` | Windows drive information |
| `PLAN.md` | Roadmap and acceptance criteria |

## Project and author

DevSweep was created by [Abdulhameed Yusuff](https://github.com/youngyusuff6).

DevSweep is available under the [MIT License](LICENSE).
