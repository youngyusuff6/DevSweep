import React from 'react'
import { createRoot } from 'react-dom/client'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { ArrowRight, CheckCircle2, Clock3, Folder, HardDrive, LoaderCircle, Play, RefreshCw, ScanSearch, Square, TriangleAlert } from 'lucide-react'
import './style.css'

const desktopAvailable = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
const desktopMessage = 'DevSweep is running in a browser tab. Open the desktop window with npm.cmd run tauri dev from the project folder.'

type Drive = { path: string; filesystem: string; totalBytes: number; freeBytes: number }
type FileRow = { path: string; name: string; bytes: number; canClean?: boolean; cleaned?: boolean }
type DirectoryRow = FileRow & { files: number }
type Opportunity = { path: string; name: string; category: string; bytes: number; risk: string; rationale: string; consequence: string; restoration: string; complete: boolean; cleanable: boolean; cleaned: boolean }
type FilePreview = { token: number; path: string; name: string; logicalBytes: number; permanent: boolean }
type CleanupResult = { path: string; freeBefore: number | null; freeAfter: number | null; actualFreeChange: number | null }
type CleanupStage = { path: string; stage: 'reviewing' | 'checking' | 'removing' }
type Scan = {
  id: number; root: string; mode: 'quick' | 'full'; status: 'scanning' | 'cancelling' | 'cancelled' | 'complete';
  elapsedMs: number; files: number; directories: number; bytes: number; errors: number; skippedSystem: number;
  errorSamples: string[]; largestFiles: FileRow[]; largestDirectories: DirectoryRow[]; opportunities: Opportunity[]
}

const formatBytes = (bytes: number) => {
  if (!Number.isFinite(bytes)) return '—'
  if (bytes < 1024) return `${bytes} B`
  const units = ['KB', 'MB', 'GB', 'TB', 'PB']
  const index = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)) - 1, units.length - 1)
  return `${(bytes / 1024 ** (index + 1)).toFixed(bytes / 1024 ** (index + 1) >= 10 ? 1 : 2)} ${units[index]}`
}

function App() {
  const [drives, setDrives] = React.useState<Drive[]>([])
  const [selected, setSelected] = React.useState('')
  const [path, setPath] = React.useState('')
  const [scan, setScan] = React.useState<Scan | null>(null)
  const [error, setError] = React.useState(desktopAvailable ? '' : desktopMessage)
  const [loading, setLoading] = React.useState(desktopAvailable)
  const [working, setWorking] = React.useState(false)
  const [folderPath, setFolderPath] = React.useState('')
  const [folderRows, setFolderRows] = React.useState<DirectoryRow[]>([])
  const [folderOffset, setFolderOffset] = React.useState(0)
  const [folderFiles, setFolderFiles] = React.useState<FileRow[]>([])
  const [fileOffset, setFileOffset] = React.useState(0)
  const [cleanupActivePath, setCleanupActivePath] = React.useState('')
  const [cleanupFailure, setCleanupFailure] = React.useState<{ path: string; message: string } | null>(null)
  const [cleanupAccepted, setCleanupAccepted] = React.useState(false)
  const [cleanupBusy, setCleanupBusy] = React.useState(false)
  const [cleanupNotice, setCleanupNotice] = React.useState('')
  const [cleanupStage, setCleanupStage] = React.useState<CleanupStage | null>(null)
  const [fileChoice, setFileChoice] = React.useState<FileRow | null>(null)
  const [filePreview, setFilePreview] = React.useState<FilePreview | null>(null)
  const [typedFileName, setTypedFileName] = React.useState('')

  const refreshDrives = React.useCallback(async () => {
    if (!desktopAvailable) { setError(desktopMessage); setLoading(false); return }
    setError('')
    try {
      const result = await invoke<Drive[]>('list_drives')
      setDrives(result)
      setSelected(previous => previous || result[0]?.path || '')
      setPath(previous => previous || result[0]?.path || '')
    } catch (cause) { setError(String(cause)) }
    finally { setLoading(false) }
  }, [])

  React.useEffect(() => {
    if (!desktopAvailable) return
    void refreshDrives()
    void invoke<Scan | null>('get_scan').then(setScan).catch(cause => setError(String(cause)))
  }, [refreshDrives])

  React.useEffect(() => {
    if (!desktopAvailable) return
    let disposed = false
    let unlisten: (() => void) | undefined
    void listen<CleanupStage>('cleanup-stage', event => setCleanupStage(event.payload))
      .then(stop => { if (disposed) stop(); else unlisten = stop })
      .catch(cause => setError(String(cause)))
    return () => { disposed = true; unlisten?.() }
  }, [])

  React.useEffect(() => {
    if (!cleanupNotice) return
    const timer = window.setTimeout(() => setCleanupNotice(''), 7000)
    return () => window.clearTimeout(timer)
  }, [cleanupNotice])

  React.useEffect(() => {
    if (!scan || (scan.status !== 'scanning' && scan.status !== 'cancelling')) return
    const timer = window.setInterval(() => {
      void invoke<Scan | null>('get_scan').then(setScan).catch(cause => setError(String(cause)))
    }, 650)
    return () => window.clearInterval(timer)
  }, [scan?.status, scan?.id])

  const start = async (mode: 'quick' | 'full') => {
    if (!desktopAvailable) { setError(desktopMessage); return }
    if (!path.trim()) return
    setError(''); setWorking(true)
    try {
      const next = await invoke<Scan>(mode === 'quick' ? 'start_quick_scan' : 'start_scan', { path: path.trim() })
      setScan(next); setFolderPath(''); setFolderRows([]); setFolderOffset(0); setFolderFiles([]); setFileOffset(0)
    }
    catch (cause) { setError(String(cause)) }
    finally { setWorking(false) }
  }
  const cancel = async () => {
    if (!desktopAvailable) { setError(desktopMessage); return }
    try { await invoke('cancel_scan') }
    catch (cause) { setError(String(cause)) }
  }
  const reviewCleanup = async (item: Opportunity) => {
    if (!scan || !item.cleanable || cleanupBusy) return
    setError(''); setCleanupFailure(null); setCleanupActivePath(item.path); setCleanupStage({ path: item.path, stage: 'reviewing' }); setCleanupBusy(true); setCleanupNotice('')
    try {
      const result = await invoke<CleanupResult>('recycle_candidate', { scanId: scan.id, path: item.path })
      setCleanupNotice('Moved to Recycle Bin: ' + result.path + '. Measured free-space change: ' +
        (result.actualFreeChange === null ? 'unavailable' : formatBytes(Math.abs(result.actualFreeChange)) +
          (result.actualFreeChange < 0 ? ' less free' : ' more free')) + '.')
      void invoke<Scan | null>('get_scan').then(setScan, () => undefined)
      void refreshDrives()
    } catch (cause) {
      if (String(cause) !== 'Cleanup was not confirmed') setCleanupFailure({ path: item.path, message: String(cause) })
    }
    finally { setCleanupBusy(false); setCleanupActivePath(''); setCleanupStage(null) }
  }
  const reviewFile = async (permanent: boolean) => {
    if (!scan || !fileChoice?.canClean) return
    setCleanupBusy(true); setError('')
    try {
      const next = await invoke<FilePreview>('preview_file_cleanup', {
        scanId: scan.id, path: fileChoice.path, permanent,
      })
      setFileChoice(null); setFilePreview(next); setCleanupAccepted(false); setTypedFileName('')
    } catch (cause) { setError(String(cause)) }
    finally { setCleanupBusy(false) }
  }
  const executeFile = async () => {
    if (!filePreview || !cleanupAccepted) return
    setCleanupBusy(true); setError(''); setCleanupNotice(''); setCleanupStage({ path: filePreview.path, stage: 'reviewing' })
    try {
      const result = await invoke<CleanupResult>('execute_file_cleanup', {
        token: filePreview.token, typedName: typedFileName,
      })
      const action = filePreview.permanent ? 'Permanently deleted' : 'Moved to Recycle Bin'
      setFilePreview(null); setCleanupAccepted(false); setTypedFileName('')
      setCleanupNotice(action + ': ' + result.path + '. Measured free-space change: ' +
        (result.actualFreeChange === null ? 'unavailable' : formatBytes(Math.abs(result.actualFreeChange)) +
          (result.actualFreeChange < 0 ? ' less free' : ' more free')) + '.')
      setFolderFiles(rows => rows.map(row => row.path === result.path ? { ...row, cleaned: true, canClean: false } : row))
      void invoke<Scan | null>('get_scan').then(setScan, () => undefined)
      void refreshDrives()
    } catch (cause) { setFilePreview(null); setCleanupAccepted(false); setError(String(cause)) }
    finally { setCleanupBusy(false); setCleanupStage(null) }
  }
  const busy = scan?.status === 'scanning' || scan?.status === 'cancelling'
  const browse = React.useCallback(async (target: string, offset = 0) => {
    if (!scan) return
    try {
      const rows = await invoke<DirectoryRow[]>('list_directories', { scanId: scan.id, path: target, offset, limit: 100 })
      const files = await invoke<FileRow[]>('list_files', { scanId: scan.id, path: target, offset: 0, limit: 100 })
      setFolderPath(target); setFolderRows(rows); setFolderOffset(offset); setFolderFiles(files); setFileOffset(0); setError('')
    } catch (cause) { setError(String(cause)) }
  }, [scan?.id, scan?.status])
  const browseMoreFiles = async () => {
    if (!scan || !folderPath) return
    try {
      const offset = fileOffset + 100
      const files = await invoke<FileRow[]>('list_files', { scanId: scan.id, path: folderPath, offset, limit: 100 })
      setFolderFiles(files); setFileOffset(offset)
    } catch (cause) { setError(String(cause)) }
  }
  React.useEffect(() => {
    if (scan?.status === 'complete' && !folderPath && scan.mode === 'full') void browse(scan.root)
  }, [scan?.status, scan?.id, scan?.mode, scan?.root, folderPath, browse])
  React.useEffect(() => {
    if (fileChoice || filePreview) document.getElementById('file-action')?.scrollIntoView({ behavior: 'smooth', block: 'center' })
  }, [fileChoice, filePreview])
  const selectedDrive = drives.find(drive => drive.path === selected)
  const used = selectedDrive ? selectedDrive.totalBytes - selectedDrive.freeBytes : 0
  const usedPercent = selectedDrive?.totalBytes ? Math.round(used / selectedDrive.totalBytes * 100) : 0
  const eligibleOpportunities = scan?.opportunities.filter(item => item.cleanable) || []

  return <div className="app">
    <main className="main">
      <header className="topbar"><div className="topbar-title"><img className="header-logo" src="/icon.png" alt="DevSweep logo"/><div><span className="eyebrow">DISK CLEANUP FOR DEVELOPERS</span><h1>DevSweep</h1><p>Find dependencies, build output, caches, and large files taking up your Windows drive.</p></div></div><div className="local-pill"><span className="local-dot"/> LOCAL &amp; OFFLINE</div></header>

      {error && <div className="alert" role="alert"><TriangleAlert size={18}/><span>{error}</span><button onClick={() => setError('')} aria-label="Dismiss error">×</button></div>}
      {cleanupNotice && <div className="cleanup-notice" role="status"><CheckCircle2 size={18}/><span>{cleanupNotice}</span><button type="button" onClick={() => setCleanupNotice('')} aria-label="Dismiss cleanup result">×</button></div>}
      {fileChoice && <section className="file-action-panel" id="file-action" aria-labelledby="file-choice-title">
        <h2 id="file-choice-title">Choose how to handle this file</h2>
        <p className="file-action-path">{fileChoice.path}</p>
        <p>Logical size: <strong>{formatBytes(fileChoice.bytes)}</strong>. Moving to the Recycle Bin is reversible but usually does not free space yet.</p>
        <div className="modal-actions"><button className="stop-button" onClick={() => setFileChoice(null)} disabled={cleanupBusy}>Close</button><button className="stop-button" onClick={() => void reviewFile(false)} disabled={cleanupBusy}>Recycle Bin</button><button className="danger-button" onClick={() => void reviewFile(true)} disabled={cleanupBusy}>Permanent delete</button></div>
      </section>}
      {filePreview && <section className="file-action-panel" id="file-action" aria-labelledby="file-delete-title">
        <h2 id="file-delete-title">{filePreview.permanent ? 'Permanently delete file' : 'Move file to Recycle Bin'}</h2>
        <p className="file-action-path">{filePreview.path}</p>
        <p>Logical size: <strong>{formatBytes(filePreview.logicalBytes)}</strong>.</p>
        <p>{filePreview.permanent ? 'This bypasses the Recycle Bin and may free storage immediately. It is not secure erasure.' : 'You can restore this file from the Recycle Bin. This usually does not immediately free disk space.'}</p>
        {filePreview.permanent && <label className="typed-label">Type the exact file name to confirm<input value={typedFileName} onChange={event => setTypedFileName(event.target.value)} placeholder={filePreview.name} autoComplete="off"/></label>}
        <label className="confirm-label"><input type="checkbox" checked={cleanupAccepted} onChange={event => setCleanupAccepted(event.target.checked)}/> I reviewed this exact file and understand the selected action.</label>
        {cleanupBusy && <p className="cleanup-loading" role="status"><LoaderCircle className="spin" size={17}/>{cleanupStage?.stage === 'reviewing' ? 'Review the file in the Windows confirmation.' : cleanupStage?.stage === 'checking' ? 'Checking the file again before moving it.' : 'Removing the file…'}</p>}
        <div className="modal-actions"><button className="stop-button" onClick={() => setFilePreview(null)} disabled={cleanupBusy}>Close</button><button className={filePreview.permanent ? 'danger-button' : 'primary-button'} onClick={() => void executeFile()} disabled={!cleanupAccepted || cleanupBusy || (filePreview.permanent && typedFileName !== filePreview.name)}>{cleanupBusy ? <><LoaderCircle className="spin" size={16}/>{cleanupStage?.stage === 'reviewing' ? 'Reviewing…' : cleanupStage?.stage === 'checking' ? 'Checking…' : 'Removing…'}</> : 'Confirm in Windows…'}</button></div>
      </section>}

      <section className="section"><div className="section-head"><div><h2>Your drives</h2><p>Select a drive to see its space and start a scan.</p></div><button className="icon-button" onClick={() => void refreshDrives()} title="Refresh drives" aria-label="Refresh drives"><RefreshCw size={17}/></button></div>
        <div className="drive-grid">{loading ? <div className="empty">Loading drives…</div> : drives.length === 0 ? <div className="empty">No supported drives were found.</div> : drives.map(drive => {
          const percent = drive.totalBytes ? Math.round((drive.totalBytes - drive.freeBytes) / drive.totalBytes * 100) : 0
          return <button className={`drive-card ${selected === drive.path ? 'selected' : ''}`} key={drive.path} onClick={() => { setSelected(drive.path); setPath(drive.path) }} aria-pressed={selected === drive.path}>
            <div className="drive-top"><div className="drive-icon"><HardDrive size={23}/></div><span className="drive-chevron"><ArrowRight size={18}/></span></div>
            <div className="drive-name">Local Disk <span>({drive.path.slice(0, 2)})</span></div><div className="drive-type">{drive.filesystem}</div>
            <div className="meter"><span style={{ width: `${percent}%` }}/></div>
            <div className="drive-space"><strong>{formatBytes(drive.freeBytes)} free</strong><span>of {formatBytes(drive.totalBytes)}</span></div>
          </button>
        })}</div>
      </section>

      <section className="scan-panel" id="scanner"><div className="scan-panel-text"><div className="scan-panel-icon"><ScanSearch size={24}/></div><div><h2>Scan a location</h2><p>Quick Scan finds developer caches and project folders verified by manifests. Full Scan checks every accessible file and can take minutes on a large drive.</p></div></div>
        <div className="scan-form"><label htmlFor="scan-path">DRIVE OR FOLDER</label><div className="scan-input-row"><input id="scan-path" value={path} onChange={event => setPath(event.target.value)} placeholder="C:\ or C:\Users\YourName" onKeyDown={event => { if (event.key === 'Enter') void start('quick') }}/><button className="primary-button" onClick={() => void start('quick')} disabled={!desktopAvailable || busy || working || !path.trim()}>{working ? <LoaderCircle className="spin" size={16}/> : <Play size={16} fill="currentColor"/>} Quick Scan</button><button className="stop-button" onClick={() => void start('full')} disabled={!desktopAvailable || busy || working || !path.trim()}>Full Scan</button>{busy && <button className="stop-button" onClick={() => void cancel()} disabled={scan?.status === 'cancelling'}><Square size={14} fill="currentColor"/> Cancel</button>}</div></div>
      </section>

      {scan ? <>
        <div className="scan-status"><div className={`status-icon ${scan.status}`}>{busy ? <LoaderCircle className="spin" size={19}/> : scan.status === 'complete' ? <CheckCircle2 size={19}/> : <Square size={17}/>}</div><div><strong>{scan.status === 'complete' ? 'Scan complete' : scan.status === 'cancelled' ? 'Scan cancelled' : scan.status === 'cancelling' ? 'Stopping scan…' : 'Scanning your files…'}</strong><span title={scan.root}>{scan.root}</span></div><div className="status-time"><Clock3 size={15}/> {(scan.elapsedMs / 1000).toFixed(1)}s</div></div>
        <div className="stat-grid"><Stat label="FILES FOUND" value={scan.files.toLocaleString()} icon={<Folder size={19}/>}/><Stat label="FOLDERS SCANNED" value={scan.directories.toLocaleString()} icon={<ScanSearch size={19}/>}/><Stat label="LOGICAL SIZE" value={formatBytes(scan.bytes)} icon={<HardDrive size={19}/>}/><Stat label="ACCESS ERRORS" value={scan.errors.toLocaleString()} icon={<TriangleAlert size={19}/>}/></div>
        {scan.mode === 'quick' && scan.status === 'complete' && <div className="scan-insight"><div><span>READY TO REVIEW</span><strong>{eligibleOpportunities.length} {eligibleOpportunities.length === 1 ? 'folder' : 'folders'}</strong></div><div><span>LARGEST VERIFIED FOLDER</span><strong>{eligibleOpportunities[0] ? `${eligibleOpportunities[0].name} · ${formatBytes(eligibleOpportunities[0].bytes)}` : 'None found'}</strong></div><p>Sizes shown here are logical sizes, not guaranteed free space.</p></div>}
        {scan.mode === 'quick' && <div className="scan-note">Quick Scan checks selected known caches and project artifacts. It does not inventory the entire drive or clean anything automatically.</div>}
        {scan.mode === 'full' && busy && <div className="scan-note">Full Scan is reading every accessible file in this location. Large drives can take several minutes. You can cancel at any time.</div>}
        {scan.opportunities.some(item => item.cleaned) && <div className="scan-note">These scan sizes were measured before cleanup. Run Quick Scan again to refresh them.</div>}
        {scan.skippedSystem > 0 && <div className="scan-note">{scan.skippedSystem} protected Windows areas skipped. These are not cleanup recommendations, so scanned size will be lower than drive usage.</div>}
        {scan.errors > 0 && <details className="errors"><summary>{scan.errors} inaccessible path{scan.errors === 1 ? '' : 's'} (usually Windows or application permissions)</summary><ul>{scan.errorSamples.map((sample, index) => <li key={index}>{sample}</li>)}</ul></details>}
        {scan.mode === 'quick' && <section className="opportunities">
          <div className="results-head"><div><h2>Developer cleanup</h2><p>Dependencies, build output, and caches with measured logical sizes. Review each folder before removal.</p></div><span>{scan.opportunities.length}</span></div>
          {scan.opportunities.length ? scan.opportunities.map(item => <div className="opportunity" key={item.path}>
            <div><strong>{item.category}: {item.name}</strong><p title={item.path}>{item.path}</p><small>{item.rationale}. {item.consequence}. Restore: {item.restoration}.</small></div>
            <div className="opportunity-meta">
              <span className={item.risk === 'Low' ? 'risk-low' : 'risk-review'}>{item.risk} risk</span>
              <strong>{item.cleaned ? 'In Recycle Bin' : item.complete ? formatBytes(item.bytes) : busy ? 'Measuring…' : 'Partial size'}</strong>
              {item.cleanable && <button className="primary-button" onClick={() => void reviewCleanup(item)} disabled={cleanupBusy}>{cleanupActivePath === item.path ? <><LoaderCircle className="spin" size={16}/>{cleanupStage?.path === item.path && cleanupStage.stage === 'reviewing' ? 'Reviewing…' : cleanupStage?.stage === 'checking' ? 'Checking…' : 'Removing…'}</> : 'Review in Windows…'}</button>}
              <button className="open-button" onClick={() => void invoke('open_opportunity', { scanId: scan.id, path: item.path }).catch(cause => setError(String(cause)))}>Open folder</button>
            </div>
            {cleanupActivePath === item.path && <p className="opportunity-status cleanup-loading" role="status"><LoaderCircle className="spin" size={17}/>{cleanupStage?.stage === 'reviewing' ? 'Review the folder in the Windows confirmation.' : cleanupStage?.stage === 'checking' ? 'Checking every item before the move. Large folders may take time.' : 'Moving the folder to the Recycle Bin…'}</p>}
            {cleanupFailure?.path === item.path && <p className="opportunity-error" role="alert">{cleanupFailure.message}</p>}
          </div>) : <div className="result-empty">{busy ? 'Finding caches and projects…' : 'No known cache or verified project artifact found in this location.'}</div>}
        </section>}
        {scan.mode === 'full' && scan.status === 'complete' && <section className="results folder-explorer"><div className="results-head"><div><h2>Explore folders</h2><p title={folderPath}>{folderPath || scan.root}</p></div><button className="stop-button" onClick={() => void browse(folderPath === scan.root ? scan.root : folderPath.replace(/[\\/][^\\/]+$/, '') || scan.root)} disabled={folderPath === scan.root}>Up</button></div><div className="result-list">{folderRows.map(row => <button className="folder-row" key={row.path} onClick={() => void browse(row.path)}><Folder size={18}/><span title={row.path}>{row.name}</span><strong>{formatBytes(row.bytes)}</strong><ArrowRight size={16}/></button>)}{folderRows.length === 0 && <div className="result-empty">No subfolders here.</div>}</div>{folderRows.length === 100 && <button className="more-button" onClick={() => void browse(folderPath, folderOffset + 100)}>Next 100 folders</button>}</section>}
        {scan.mode === 'full' && scan.status === 'complete' && <div className="folder-files"><ResultTable title="Files in this folder" subtitle="Click an eligible file to review cleanup" rows={folderFiles} kind="file" onSelect={row => row.canClean && setFileChoice(row)}/>{folderFiles.length === 100 && <button className="more-button" onClick={() => void browseMoreFiles()}>Next 100 files</button>}</div>}
        <div className="results-grid"><ResultTable title={scan.mode === 'quick' ? 'Largest scanned folders' : 'Largest root folders'} subtitle="Click to explore a folder" rows={scan.largestDirectories} kind="folder" onSelect={scan.mode === 'full' && scan.status === 'complete' ? row => void browse(row.path) : undefined}/><ResultTable title="Largest files" subtitle="Click an eligible file to review cleanup" rows={scan.largestFiles} kind="file" onSelect={scan.mode === 'full' && scan.status === 'complete' ? row => row.canClean && setFileChoice(row) : undefined}/></div>
      </> : <div className="welcome"><div className="welcome-symbol"><HardDrive size={29}/></div><div><h2>Ready when you are</h2><p>{selectedDrive ? `${formatBytes(used)} used on ${selectedDrive.path} (${usedPercent}% full). Scan it to see where that space goes.` : 'Choose a drive or enter a folder path to explore its contents.'}</p></div></div>}
      <footer><span>DevSweep by <a href="https://github.com/youngyusuff6" target="_blank" rel="noreferrer">Abdulhameed Yusuff</a>.</span><span>Logical sizes are shown; allocated disk space and hard links are not fully accounted for yet.</span></footer>
    </main>
  </div>
}

function Stat({ label, value, icon }: { label: string; value: string; icon: React.ReactNode }) {
  return <div className="stat"><div className="stat-icon">{icon}</div><div><span>{label}</span><strong>{value}</strong></div></div>
}

function ResultTable({ title, subtitle, rows, kind, onSelect }: { title: string; subtitle: string; rows: FileRow[]; kind: 'folder' | 'file'; onSelect?: (row: FileRow) => void }) {
  return <section className="results">
    <div className="results-head"><div><h2>{title}</h2><p>{subtitle}</p></div><span>{rows.length}</span></div>
    {rows.length ? <div className="result-list">{rows.map((row, index) =>
      <button className={'result-row result-button' + (onSelect && !row.cleaned && (kind === 'folder' || row.canClean) ? ' selectable' : '')} key={row.path}
        onClick={() => onSelect?.(row)} disabled={!onSelect || !!row.cleaned || (kind === 'file' && !row.canClean)}>
        <span className="rank">{String(index + 1).padStart(2, '0')}</span>
        <div className="result-icon">{kind === 'folder' ? <Folder size={18}/> : <HardDrive size={18}/>}</div>
        <div className="result-text"><strong title={row.name}>{row.name}</strong><span title={row.path}>{row.path}</span></div>
        <strong className="result-size">{row.cleaned ? 'Cleaned' : formatBytes(row.bytes)}</strong>
      </button>)}</div> : <div className="result-empty">{kind === 'folder' ? 'No subfolders found yet.' : 'No files found yet.'}</div>}
  </section>
}

createRoot(document.getElementById('root')!).render(<React.StrictMode><App/></React.StrictMode>)
