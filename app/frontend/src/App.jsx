import SceneGraph from './SceneGraph'
import React, { useEffect, useMemo, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import {
  ArrowLeft,
  ArrowRight,
  Box,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Cpu,
  Film,
  FolderOpen,
  Layers,
  Loader2,
  Package,
  Play,
  RefreshCw,
  Search,
  Settings,
  Sparkles,
  Terminal,
  Trash2,
  Wrench,
  X,
  XCircle,
} from 'lucide-react'

const STEPS = [
  { id: 0, label: 'Source' },
  { id: 1, label: 'Packs' },
  { id: 2, label: 'Select Animations' },
  { id: 3, label: 'Review & Retarget' },
  { id: 4, label: 'Edit in Blender' },
  { id: 5, label: 'Cook & Package' },
]

function slugify(str) {
  return (str || 'custom_pack')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 32) || 'custom_pack'
}

export default function App() {
  const [step, setStep] = useState(0)
  const [source, setSource] = useState({ kind: 'local', url: '', path: '' })
  const [sourceBusy, setSourceBusy] = useState(false)
  const [health, setHealth] = useState(null)
  // the last error, shown in a banner until closed (an alert() lost long messages and blocked the window)
  const [errorMsg, setErrorMsg] = useState('')
  const fail = e => setErrorMsg(String(e))

  // Step 1: Packs
  const [packs, setPacks] = useState([])
  const [loadingPacks, setLoadingPacks] = useState(false)
  const [packQuery, setPackQuery] = useState('')
  const [authorFilter, setAuthorFilter] = useState('ALL')
  const [selectedPack, setSelectedPack] = useState(null)

  // Step 2: Scenes
  const [scenes, setScenes] = useState([])
  const [loadingScenes, setLoadingScenes] = useState(false)
  const [sceneQuery, setSceneQuery] = useState('')
  const [actorFilter, setActorFilter] = useState('ALL')
  const [selectedRelFiles, setSelectedRelFiles] = useState(new Set())
  const [expandedScenes, setExpandedScenes] = useState(new Set())

  // Step 3: Review & Retarget
  const [packId, setPackId] = useState('')
  const [prTitle, setPrTitle] = useState('')
  const [editPacks, setEditPacks] = useState([])
  const [ourGraph, setOurGraph] = useState([])
  const [openingPack, setOpeningPack] = useState('')
  const [ourPicked, setOurPicked] = useState(new Set())
  // the Blender page's scene names to show (our pack's ticked scenes); null shows all
  const [blenderOnly, setBlenderOnly] = useState(null)
  // the Pack ID the last port ran under: Blender and Package work on it, whatever the box says now
  const [portedId, setPortedId] = useState('')
  const workId = portedId || packId
  // earlier ports of the open pack (find_progress): shown as "resume or port again" until one is picked
  const [progress, setProgress] = useState([])
  // the port whose Clean up was clicked once: the second click deletes it
  const [cleanArmed, setCleanArmed] = useState(null)

  function resume(p) {
    setPackId(p.pack_id)
    setPortedId(p.pack_id)
    setRetargetJob({ id: '', status: 'done', stage: 'Resumed', result: { pack_id: p.pack_id } })
    setProgress([])
    loadWorkbench(p.pack_id)
    setStep(4)
  }
  const [displayName, setDisplayName] = useState('')
  const [retargetJob, setRetargetJob] = useState(null)
  const [retargetPrompt, setRetargetPrompt] = useState(false)

  // Step 4: Blender Workbench
  const [workbenchScenes, setWorkbenchScenes] = useState([])
  const [loadingWorkbench, setLoadingWorkbench] = useState(false)
  const [maleBodies, setMaleBodies] = useState({})
  const [femaleBodies, setFemaleBodies] = useState({})
  // the stage a Blender call runs for; while set, every stage's buttons wait (the app runs one call at a time)
  const [busyStage, setBusyStage] = useState('')
  const [gifSecs, setGifSecs] = useState(0)

  // Step 5: Package
  const [version, setVersion] = useState('0.1.0')
  const [allBodies, setAllBodies] = useState(true)
  const [applyBlender, setApplyBlender] = useState(true)
  const [packageJob, setPackageJob] = useState(null)

  // the Version box starts at the next free version for this pack, whenever the package step opens
  useEffect(() => {
    if (step !== 5 || !workId) return
    invoke('get_next_version', { packId: workId }).then(setVersion).catch(fail)
  }, [step, workId, packageJob?.status])

  // our packs: who the user is on GitHub and where a pull request goes, read when the package step opens
  const [gitHub, setGitHub] = useState(null)
  const [gitHubBusy, setGitHubBusy] = useState(false)
  async function readGitHub(fork = false) {
    setGitHubBusy(true)
    try {
      setGitHub(await invoke(fork ? 'github_fork' : 'github_status', { pack: workId }))
    } catch (e) {
      setGitHub({ mode: 'error', note: String(e) })
    } finally {
      setGitHubBusy(false)
    }
  }
  useEffect(() => {
    if (step === 5 && workId && selectedPack?.format === 'edit') readGitHub()
  }, [step, workId, selectedPack?.format])

  // Setup / Settings modal
  const [showSetup, setShowSetup] = useState(false)
  const [settings, setSettings] = useState(null)
  const [savingSetup, setSavingSetup] = useState(false)

  // Shared live log viewer
  const [logs, setLogs] = useState([])
  const [showLogs, setShowLogs] = useState(false)
  const logEndRef = useRef(null)
  const activeJobIdRef = useRef(null)

  useEffect(() => {
    invoke('get_source').then(setSource).catch(fail)
  }, [])

  useEffect(() => {
    invoke('get_health')
      .then(h => {
        setHealth(h)
        if (h && !h.ok) {
          openSetup()
        }
      })
      .catch(e => fail(`Checking the tools failed: ${e}`))

    // the app runs one job at a time, so every event is the running job's: no id check that could drop the
    // first lines (sent before invoke() returned the id)
    const unlistenPromise = listen('job-event', ev => {
      const data = ev.payload
      if (!data) return
      activeJobIdRef.current = data.job_id
      if (data.line) {
        setLogs(prev => [...prev, data.line])
      }
      if (data.kind === 'retarget') {
        setRetargetJob({
          id: data.job_id,
          status: data.status,
          stage: data.stage,
          result: data.result,
          error: data.error,
        })
        if (data.status === 'done') {
          if (data.result?.pack_id) setPortedId(data.result.pack_id)
          setRetargetPrompt(true)
        }
      } else if (data.kind === 'package') {
        setPackageJob({
          id: data.job_id,
          status: data.status,
          stage: data.stage,
          result: data.result,
          error: data.error,
        })
      }
    })

    return () => {
      unlistenPromise.then(fn => fn())
    }
  }, [])

  useEffect(() => {
    if (showLogs && logEndRef.current) {
      logEndRef.current.scrollIntoView({ behavior: 'smooth' })
    }
  }, [logs, showLogs])

  async function useSource() {
    setSourceBusy(true)
    try {
      await invoke('set_source', { src: source })
      setPacks([])
      setSelectedPack(null)
      await loadPacks()
      setStep(1)
    } catch (e) {
      fail(e)
    } finally {
      setSourceBusy(false)
    }
  }

  async function loadPacks() {
    setLoadingPacks(true)
    try {
      if (source.kind === 'ours') {
        setEditPacks((await invoke('list_edit_packs')) || [])
        return
      }
      const list = await invoke('list_packs')
      setPacks(list || [])
    } catch (e) {
      fail(e)
    } finally {
      setLoadingPacks(false)
    }
  }

  // one of our shipped packs: straight to Blender, nothing is retargeted
  async function openOurPack(p) {
    setSelectedPack({ name: p.id, path: p.path, format: 'edit' })
    setPackId(p.id)
    setPortedId(p.id)
    setDisplayName(p.id)
    setPackageJob(null)
    setOurPicked(new Set())
    setBlenderOnly(null)
    setOpeningPack(p.id)
    try {
      setOurGraph((await invoke('pack_scene_graph', { pack: p.id })) || [])
      setStep(2)
      await loadWorkbench(p.id)
    } catch (e) {
      fail(e)
    } finally {
      setOpeningPack('')
    }
  }

  async function openPack(pack) {
    setSelectedPack(pack)
    setBlenderOnly(null)
    setScenes([])
    setSelectedRelFiles(new Set())
    setSceneQuery('')
    setActorFilter('ALL')
    setRetargetJob(null)
    setPortedId('')
    setRetargetPrompt(false)
    setPackageJob(null)
    setWorkbenchScenes([])
    setMaleBodies({})
    setFemaleBodies({})
    // OpenSex is the port's own pack: always ported into "opensex"
    const defaultId = slugify(pack.name.replace(/for ostim standalone/i, ''))
    setPackId(defaultId)
    setDisplayName(pack.name)
    setStep(2)
    setProgress([])
    setCleanArmed(null)
    invoke('find_progress', { path: pack.path, defaultId })
      .then(p => setProgress(p || []))
      .catch(e => fail(`Looking for earlier work failed: ${e}`))
    setLoadingScenes(true)
    try {
      const list = await invoke('list_pack_scenes', { path: pack.path, fmt: pack.format })
      setScenes(list || [])
      // what this pack id already holds starts ticked: a port runs on exactly what is ticked
      const held = new Set(await invoke('get_held_scenes', { packId: defaultId, path: pack.path }))
      const ticked = (list || []).filter(s => held.has(s.id) && !s.why_not).map(s => s.key)
      setSelectedRelFiles(new Set(ticked))
    } catch (e) {
      fail(e)
    } finally {
      setLoadingScenes(false)
    }
  }

  const authors = useMemo(() => {
    const s = new Set(packs.map(p => p.author))
    return ['ALL', ...Array.from(s).sort()]
  }, [packs])

  const filteredPacks = useMemo(() => {
    const q = packQuery.trim().toLowerCase()
    return packs.filter(p => {
      if (authorFilter !== 'ALL' && p.author !== authorFilter) return false
      if (!q) return true
      return p.name.toLowerCase().includes(q) || p.author.toLowerCase().includes(q)
    })
  }, [packs, packQuery, authorFilter])

  const filteredScenes = useMemo(() => {
    const q = sceneQuery.trim().toLowerCase()
    return scenes.filter(s => {
      if (actorFilter === '2P' && s.actors_count !== 2) return false
      if (actorFilter === '3P+' && s.actors_count < 3) return false
      if (!q) return true
      if (String(s.index) === q) return true
      if (s.id.toLowerCase().includes(q) || s.name.toLowerCase().includes(q)) return true
      if ((s.tags || []).some(t => t.toLowerCase().includes(q))) return true
      if ((s.furniture || '').toLowerCase().includes(q)) return true
      return s.stages.some(
        st =>
          st.animation.toLowerCase().includes(q) ||
          st.clips.some(c => c.toLowerCase().includes(q)),
      )
    })
  }, [scenes, sceneQuery, actorFilter])

  const selectedSceneList = useMemo(
    () => scenes.filter(s => selectedRelFiles.has(s.key) && !s.why_not),
    [scenes, selectedRelFiles],
  )


  function toggleScene(relFile) {
    setSelectedRelFiles(prev => {
      const next = new Set(prev)
      if (next.has(relFile)) next.delete(relFile)
      else next.add(relFile)
      return next
    })
  }

  // why a scene cannot be ported, or '': its file is unreadable, or (OStim) the pack ships none of its clips
  // the backend's rule (scanner::mark), the same one the run's test checks against the cut-down copy
  const unportable = sc => sc.why_not || ''

  function selectFiltered() {
    setSelectedRelFiles(prev => {
      const next = new Set(prev)
      filteredScenes.forEach(s => next.add(s.key))
      return next
    })
  }

  function clearSelection() {
    setSelectedRelFiles(new Set())
  }

  function toggleExpand(relFile) {
    setExpandedScenes(prev => {
      const next = new Set(prev)
      if (next.has(relFile)) next.delete(relFile)
      else next.add(relFile)
      return next
    })
  }

  async function runRetarget() {
    if (!selectedSceneList.length) return
    setRetargetPrompt(false)
    setLogs([])
    setShowLogs(true)
    try {
      const jobId = await invoke('start_retarget', {
        packId,
        packPath: selectedPack.path,
        format: selectedPack.format,
        sceneRelFiles: [...new Set(selectedSceneList.filter(s => !unportable(s)).flatMap(s => s.rel_files || [s.rel_file]))],
        sceneIds: selectedSceneList.filter(s => !unportable(s)).map(s => s.id),
      })
      activeJobIdRef.current = jobId
      setRetargetJob({ id: jobId, status: 'running', stage: 'Starting...' })
    } catch (e) {
      fail(e)
    }
  }

  async function loadWorkbench(id = workId) {
    setLoadingWorkbench(true)
    try {
      const list = await invoke('get_workbench', { packId: id })
      setWorkbenchScenes(list || [])
    } catch (e) {
      setWorkbenchScenes([])
      fail(e)
    } finally {
      setLoadingWorkbench(false)
    }
  }

  async function openInBlender(sceneKey, stage) {
    const key = `${sceneKey}:${stage}`
    const maleBody = maleBodies[key] || 'default'
    const femaleBody = femaleBodies[key] || 'default'
    setBusyStage(key)
    try {
      await invoke('open_in_blender', { packId: workId, scene: sceneKey, stage, maleBody, femaleBody })
      await loadWorkbench()
    } catch (e) {
      fail(e)
    } finally {
      setBusyStage('')
    }
  }

  async function compareGif(sceneKey, stage) {
    const key = `${sceneKey}:${stage}`
    setBusyStage(`${key}|gif`)
    setGifSecs(0)
    const tick = setInterval(() => setGifSecs(s => s + 1), 1000)
    try {
      await invoke('compare_gif', {
        packId: workId, scene: sceneKey, stage,
        maleBody: maleBodies[key] || 'default', femaleBody: femaleBodies[key] || 'default',
      })
      await loadWorkbench()
    } catch (e) {
      if (!String(e).includes('Stopped.')) fail(e)
    } finally {
      clearInterval(tick)
      setBusyStage('')
    }
  }

  async function checkStageEdits(sceneKey, stage, apply = false) {
    const key = `${sceneKey}:${stage}`
    const maleBody = maleBodies[key] || 'default'
    const femaleBody = femaleBodies[key] || 'default'
    setBusyStage(key)
    try {
      await invoke('check_stage_edits', { packId: workId, scene: sceneKey, stage, maleBody, femaleBody, apply })
      await loadWorkbench()
    } catch (e) {
      fail(e)
    } finally {
      setBusyStage('')
    }
  }

  async function runPackage() {
    setLogs([])
    setShowLogs(true)
    try {
      const jobId = await invoke('start_package', {
        packId: workId,
        displayName: displayName || workId,
        version,
        allBodies,
        applyBlender,
      })
      activeJobIdRef.current = jobId
      setPackageJob({ id: jobId, status: 'running', stage: 'Starting...' })
    } catch (e) {
      fail(e)
    }
  }

  // one of our packs: cook the edited sets into it; with pr, also a pull request of them
  async function finishEdit(pr) {
    setLogs([])
    setShowLogs(true)
    try {
      const jobId = await invoke('finish_edit', { pack: workId, pr, title: prTitle })
      activeJobIdRef.current = jobId
      setPackageJob({ id: jobId, status: 'running', stage: 'Starting...' })
    } catch (e) {
      fail(e)
    }
  }

  async function openDistFolder() {
    await invoke('open_dist_folder')
  }

  async function openSetup() {
    try {
      const s = await invoke('get_settings')
      setSettings(s)
      setShowSetup(true)
    } catch (e) {
      fail(e)
    }
  }

  async function runAutoDetect() {
    setSavingSetup(true)
    try {
      const s = await invoke('auto_detect_setup')
      setSettings(s)
      const h = await invoke('get_health')
      setHealth(h)
    } finally {
      setSavingSetup(false)
    }
  }

  async function saveSetup() {
    if (!settings) return
    setSavingSetup(true)
    try {
      const h = await invoke('save_settings', { settings })
      setHealth(h)
      await loadPacks()
      if (h.ok) setShowSetup(false)
    } catch (e) {
      fail(e)
    } finally {
      setSavingSetup(false)
    }
  }

  return (
    <div className="min-h-screen bg-zinc-950 text-zinc-100 flex flex-col">
      {/* Top Bar */}
      <header className="border-b border-zinc-800/80 bg-zinc-900/70 backdrop-blur sticky top-0 z-30">
        <div className="max-w-7xl mx-auto px-5 py-3 flex items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-lg bg-amber-500/15 border border-amber-500/30 flex items-center justify-center text-amber-400">
              <Sparkles className="w-5 h-5" />
            </div>
            <div>
              <h1 className="text-base font-semibold tracking-tight text-white">CyberpunkAnimPort Workbench</h1>
              <p className="text-xs text-zinc-400">Native Rust Desktop · OStim / SexLab → NightCityNet & AMM</p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            {health && (
              <span
                className={`text-xs px-2.5 py-1 rounded-full border ${
                  health.ok
                    ? 'bg-emerald-500/10 border-emerald-500/30 text-emerald-300'
                    : 'bg-red-500/10 border-red-500/30 text-red-300'
                }`}
              >
                {health.ok ? 'Toolchain Ready' : 'Toolchain Missing'}
              </span>
            )}
            <button
              onClick={openSetup}
              className="text-xs px-3 py-1.5 rounded-lg bg-zinc-800 hover:bg-zinc-700 border border-zinc-700 flex items-center gap-1.5"
            >
              <Settings className="w-3.5 h-3.5" />
              Locations
            </button>
            <button
              onClick={() => setShowLogs(v => !v)}
              className="text-xs px-3 py-1.5 rounded-lg bg-zinc-800 hover:bg-zinc-700 border border-zinc-700 flex items-center gap-1.5"
            >
              <Terminal className="w-3.5 h-3.5" />
              Logs {logs.length > 0 && `(${logs.length})`}
            </button>
            <button
              onClick={openDistFolder}
              className="text-xs px-3 py-1.5 rounded-lg bg-zinc-800 hover:bg-zinc-700 border border-zinc-700 flex items-center gap-1.5"
            >
              <FolderOpen className="w-3.5 h-3.5" />
              dist/
            </button>
          </div>
        </div>

        {/* Stepper */}
        <div className="max-w-7xl mx-auto px-5 pb-3 flex items-center gap-2 overflow-x-auto">
          {STEPS.map((st, i) => {
            const active = step === st.id
            const done = step > st.id
            const canClick =
              st.id <= 1 ||
              (st.id === 2 && selectedPack) ||
              (st.id === 3 && selectedSceneList.length > 0) ||
              ((st.id === 4 || st.id === 5) && retargetJob?.status === 'done')
            return (
              <React.Fragment key={st.id}>
                <button
                  disabled={!canClick}
                  onClick={() => {
                    if (st.id === 4) loadWorkbench()
                    setStep(st.id)
                  }}
                  className={`flex items-center gap-2 px-3 py-1.5 rounded-lg text-xs font-medium transition whitespace-nowrap ${
                    active
                      ? 'bg-amber-500 text-zinc-950 shadow-sm'
                      : done
                      ? 'bg-zinc-800 text-emerald-300 border border-emerald-500/25 hover:bg-zinc-700'
                      : canClick
                      ? 'bg-zinc-900 text-zinc-300 border border-zinc-800 hover:bg-zinc-800'
                      : 'bg-zinc-900/40 text-zinc-600 border border-zinc-800/50 cursor-not-allowed'
                  }`}
                >
                  <span className="w-4 h-4 rounded-full bg-black/20 flex items-center justify-center text-[10px]">
                    {done ? '✓' : i + 1}
                  </span>
                  {st.label}
                </button>
                {i < STEPS.length - 1 && <div className="h-px w-4 bg-zinc-800 shrink-0" />}
              </React.Fragment>
            )
          })}
        </div>
      </header>

      {/* Main Content */}
      <main className="flex-1 max-w-7xl w-full mx-auto px-5 py-6">
        {errorMsg && (
          // fixed to the window: a click far down the page must still see its error
          <div className="fixed bottom-4 right-4 left-4 md:left-auto md:w-[640px] z-50 max-h-[50vh] overflow-auto p-3 rounded-lg border border-red-500/60 bg-zinc-950 text-red-200 text-xs flex gap-3 shadow-2xl">
            <pre className="flex-1 whitespace-pre-wrap font-mono">{errorMsg}</pre>
            <button onClick={() => setErrorMsg('')} className="self-start px-2 py-0.5 rounded bg-zinc-800 hover:bg-zinc-700">
              Close
            </button>
          </div>
        )}
        {/* STEP 0: SOURCE */}
        {step === 0 && (
          <div className="space-y-4 max-w-2xl">
            <div>
              <h2 className="text-lg font-semibold">What do you want to work on?</h2>
              <p className="text-xs text-zinc-400">The Packs screen lists the packs this source holds.</p>
            </div>
            {[
              ['ours', 'Our packs: edit what is already converted', 'The packs in cp77modding/CyberpunkAnimations that ship their animations. Pick one, fix scenes in Blender, then update it locally or send a pull request.'],
              ['git', 'Convert a Skyrim pack: Git repository', 'Downloaded into the work folder, and updated each time you press Use.'],
              ['local', 'Convert a Skyrim pack: local folder', "A mod manager's mods folder, or one pack's own folder."],
            ].map(([kind, label, note]) => (
              <label
                key={kind}
                className={`block p-4 rounded-xl border cursor-pointer ${
                  source.kind === kind ? 'border-amber-500 bg-zinc-900' : 'border-zinc-800 bg-zinc-900/40 hover:border-zinc-700'
                }`}
              >
                <div className="flex items-center gap-2">
                  <input type="radio" checked={source.kind === kind} onChange={() => setSource(s => ({ ...s, kind }))} />
                  <span className="font-medium text-sm">{label}</span>
                </div>
                <p className="text-xs text-zinc-500 mt-1 ml-5">{note}</p>
                {source.kind === kind && kind !== 'ours' && (
                  <input
                    value={kind === 'git' ? source.url : source.path}
                    onChange={e => {
                      const v = e.target.value
                      setSource(s => (kind === 'git' ? { ...s, url: v } : { ...s, path: v }))
                    }}
                    placeholder={kind === 'git' ? 'https://github.com/<owner>/<skyrim pack>.git' :'D:\mods\...'}
                    className="mt-3 w-full px-3 py-1.5 text-sm font-mono bg-zinc-950 border border-zinc-700 rounded-lg focus:outline-none focus:border-amber-500"
                  />
                )}
              </label>
            ))}
            <button
              disabled={sourceBusy}
              onClick={useSource}
              className="px-4 py-2 text-sm font-semibold rounded-lg bg-amber-500 hover:bg-amber-400 disabled:opacity-50 text-zinc-950 flex items-center gap-2"
            >
              {sourceBusy ? <Loader2 className="w-4 h-4 animate-spin" /> : <ArrowRight className="w-4 h-4" />}
              {sourceBusy ? (source.kind === 'git' ? 'Downloading…' : 'Reading…') : 'Use this source'}
            </button>
          </div>
        )}

        {/* STEP 1: OUR PACKS (edit) */}
        {step === 1 && source.kind === 'ours' && (
          <div className="space-y-4 max-w-2xl">
            <div className="flex items-center justify-between">
              <div>
                <h2 className="text-lg font-semibold">1. Pick one of our packs to edit</h2>
                <p className="text-xs text-zinc-400">Packs that ship their animations; the scenes open straight in Blender.</p>
              </div>
              <button
                onClick={() => loadPacks()}
                className="px-3 py-1.5 text-sm bg-zinc-900 hover:bg-zinc-800 border border-zinc-800 rounded-lg flex items-center gap-1.5"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${loadingPacks ? 'animate-spin' : ''}`} />
                Refresh
              </button>
            </div>
            {editPacks.map(p => (
              <button
                key={p.id}
                disabled={!p.run_ready || !!openingPack}
                onClick={() => openOurPack(p)}
                className="w-full text-left p-4 rounded-xl border border-zinc-800 bg-zinc-900/40 hover:border-amber-500 disabled:opacity-50"
              >
                <div className="font-medium text-sm flex items-center gap-2">
                  {openingPack === p.id && <Loader2 className="w-4 h-4 animate-spin text-amber-400" />}
                  {p.id}
                  {openingPack === p.id && <span className="text-xs text-zinc-400 font-normal">Reading its scenes…</span>}
                </div>
                <div className="text-xs text-zinc-500 mt-1 font-mono">{p.path}</div>
                <div className="text-xs text-zinc-400 mt-1">
                  {p.glbs} animation files
                  {!p.run_ready && ' · its port files are not on this PC, so it cannot be opened here'}
                </div>
              </button>
            ))}
            {!loadingPacks && editPacks.length === 0 && (
              <p className="text-sm text-zinc-400">No pack in the animations folder ships its animations.</p>
            )}
          </div>
        )}

        {/* STEP 1: PACKS */}
        {step === 1 && source.kind !== 'ours' && (
          <div className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="text-lg font-semibold">1. Select a Skyrim Animation Pack</h2>
                <p className="text-xs text-zinc-400">
                  Scanned from <code className="text-zinc-300">{source.kind === 'git' ? source.url : source.path}</code>
                </p>
              </div>
              <div className="flex items-center gap-2">
                <div className="relative">
                  <Search className="w-4 h-4 text-zinc-500 absolute left-3 top-2.5" />
                  <input
                    value={packQuery}
                    onChange={e => setPackQuery(e.target.value)}
                    placeholder="Search pack or author..."
                    className="pl-9 pr-3 py-1.5 text-sm bg-zinc-900 border border-zinc-800 rounded-lg focus:outline-none focus:border-amber-500 w-64"
                  />
                </div>
                <select
                  value={authorFilter}
                  onChange={e => setAuthorFilter(e.target.value)}
                  className="px-3 py-1.5 text-sm bg-zinc-900 border border-zinc-800 rounded-lg focus:outline-none focus:border-amber-500"
                >
                  {authors.map(a => (
                    <option key={a} value={a}>
                      {a === 'ALL' ? 'All Authors' : a}
                    </option>
                  ))}
                </select>
                <button
                  onClick={() => loadPacks()}
                  className="px-3 py-1.5 text-sm bg-zinc-900 hover:bg-zinc-800 border border-zinc-800 rounded-lg flex items-center gap-1.5"
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${loadingPacks ? 'animate-spin' : ''}`} />
                  Refresh
                </button>
              </div>
            </div>

            {loadingPacks ? (
              <div className="py-20 flex flex-col items-center gap-3 text-zinc-400">
                <Loader2 className="w-6 h-6 animate-spin text-amber-400" />
                <span className="text-sm">Scanning animation packs...</span>
              </div>
            ) : (
              <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3">
                {filteredPacks.map(p => (
                  <button
                    key={p.path}
                    onClick={() => openPack(p)}
                    className="text-left p-4 rounded-xl bg-zinc-900/70 hover:bg-zinc-900 border border-zinc-800 hover:border-amber-500/50 transition group"
                  >
                    <div className="flex items-start justify-between gap-2">
                      <span className="text-xs font-medium px-2 py-0.5 rounded bg-amber-500/10 text-amber-300 border border-amber-500/20">
                        {p.author}
                      </span>
                      <span className="text-[11px] uppercase tracking-wider px-2 py-0.5 rounded bg-zinc-800 text-zinc-300">
                        {p.format}
                      </span>
                    </div>
                    <div className="mt-2.5 font-medium text-sm text-zinc-100 group-hover:text-amber-300 transition line-clamp-2">
                      {p.name}
                    </div>
                    <div className="mt-3 flex items-center gap-4 text-xs text-zinc-400">
                      <span>{p.scene_count} animations</span>
                      <span>{p.stage_count} stages</span>
                    </div>
                  </button>
                ))}
              </div>
            )}
          </div>
        )}

        {/* STEP 2 (our pack): the scenes as a graph, ticked ones go to Blender */}
        {step === 2 && selectedPack?.format === 'edit' && (
          <div className="space-y-4 pb-16">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="text-lg font-semibold">2. Pick the scenes to edit in {selectedPack.name}</h2>
                <p className="text-xs text-zinc-400">
                  Arrows show which scene leads to which. Tick the scenes to fix; only those open on the Blender page.
                </p>
              </div>
              <button
                disabled={ourPicked.size === 0 || loadingWorkbench}
                onClick={() => {
                  const pages = new Set(ourGraph.filter(s => ourPicked.has(s.key)).flatMap(s => s.pages))
                  setBlenderOnly(pages)
                  setStep(4)
                }}
                className="px-4 py-2 rounded-xl bg-amber-500 hover:bg-amber-400 disabled:opacity-40 text-zinc-950 font-semibold text-sm"
              >
                Edit {ourPicked.size || ''} in Blender →
              </button>
            </div>
            <SceneGraph
              scenes={ourGraph}
              selected={ourPicked}
              onToggle={key => {
                setOurPicked(prev => {
                  const n = new Set(prev)
                  n.has(key) ? n.delete(key) : n.add(key)
                  return n
                })
              }}
              highlight={null}
            />
          </div>
        )}

        {/* STEP 2: ANIMATIONS & STAGES TABLE */}
        {step === 2 && selectedPack && selectedPack.format !== 'edit' && (
          <div className="space-y-4 pb-16">
            {progress.length > 0 && (
              <div className="p-4 rounded-xl border border-sky-500/40 bg-sky-500/10 space-y-3">
                <div className="text-sm font-semibold text-sky-200">
                  You already worked on this pack. Resume it, or pick scenes below to port again?
                </div>
                {progress.map(p => (
                  <div key={p.pack_id} className="flex flex-wrap items-center gap-3 text-xs">
                    <code className="text-zinc-100">{p.pack_id}</code>
                    <span className="text-zinc-300">
                      {p.scenes_ported} scene{p.scenes_ported === 1 ? '' : 's'} ported
                      {p.stages_built > 0 && ` · ${p.stages_built} stage${p.stages_built === 1 ? '' : 's'} built in Blender`}
                      {p.stages_unsent > 0 && ` · ${p.stages_unsent} saved, not sent back yet`}
                      {p.stages_sent > 0 && ` · ${p.stages_sent} sent back`}
                      {' · '}last changed {new Date(p.changed * 1000).toLocaleString()}
                    </span>
                    {p.finished ? (
                      <button onClick={() => resume(p)} className="px-3 py-1 rounded-lg bg-sky-500 hover:bg-sky-400 text-zinc-950 font-semibold">
                        Resume
                      </button>
                    ) : (
                      <span className="text-amber-300">{p.stopped || 'The port did not finish'}: port it again</span>
                    )}
                    <button
                      onClick={() => {
                        // two clicks: the first arms it, the second deletes
                        if (cleanArmed !== p.pack_id) return setCleanArmed(p.pack_id)
                        setCleanArmed(null)
                        invoke('clean_up_progress', { packId: p.pack_id })
                          .then(() => {
                            setProgress(prev => prev.filter(x => x.pack_id !== p.pack_id))
                            // a deleted port is no longer the one Blender and Package work on
                            setPortedId(id => (id === p.pack_id ? '' : id))
                          })
                          .catch(e => fail(`Cleaning up ${p.pack_id} failed: ${e}`))
                      }}
                      title="Deletes this port's files and its Blender stages from this PC"
                      className={`px-3 py-1 rounded-lg border font-semibold ${cleanArmed === p.pack_id ? 'border-red-500 bg-red-500/20 text-red-300' : 'border-zinc-700 text-zinc-300 hover:bg-zinc-800'}`}
                    >
                      {cleanArmed === p.pack_id
                        ? `Delete ${p.stages_unsent > 0 ? `(${p.stages_unsent} unsent edits lost)` : 'for good'}?`
                        : 'Clean up'}
                    </button>
                  </div>
                ))}
                <button onClick={() => setProgress([])} className="text-xs text-zinc-400 hover:text-zinc-200 underline">
                  Port again instead
                </button>
              </div>
            )}
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-3">
                <button
                  onClick={() => setStep(1)}
                  className="p-2 rounded-lg bg-zinc-900 hover:bg-zinc-800 border border-zinc-800"
                >
                  <ArrowLeft className="w-4 h-4" />
                </button>
                <div>
                  <h2 className="text-lg font-semibold">{selectedPack.name}</h2>
                  <p className="text-xs text-zinc-400">
                    Author: <span className="text-zinc-200">{selectedPack.author}</span> · {scenes.length} animations
                  </p>
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <div className="relative">
                  <Search className="w-4 h-4 text-zinc-500 absolute left-3 top-2.5" />
                  <input
                    value={sceneQuery}
                    onChange={e => setSceneQuery(e.target.value)}
                    placeholder="Search #, name, stage, clip, tag..."
                    className="pl-9 pr-3 py-1.5 text-sm bg-zinc-900 border border-zinc-800 rounded-lg focus:outline-none focus:border-amber-500 w-72"
                  />
                </div>
                {['ALL', '2P', '3P+'].map(f => (
                  <button
                    key={f}
                    onClick={() => setActorFilter(f)}
                    className={`px-3 py-1.5 text-xs rounded-lg border ${
                      actorFilter === f
                        ? 'bg-amber-500/15 border-amber-500/40 text-amber-300'
                        : 'bg-zinc-900 border-zinc-800 text-zinc-400 hover:text-zinc-200'
                    }`}
                  >
                    {f}
                  </button>
                ))}
                <button
                  onClick={selectFiltered}
                  className="px-3 py-1.5 text-xs rounded-lg bg-zinc-900 hover:bg-zinc-800 border border-zinc-800"
                >
                  Select Filtered ({filteredScenes.length})
                </button>
                <button
                  onClick={clearSelection}
                  className="px-3 py-1.5 text-xs rounded-lg bg-zinc-900 hover:bg-zinc-800 border border-zinc-800 text-zinc-400"
                >
                  Clear
                </button>
              </div>
            </div>

            {loadingScenes ? (
              <div className="py-20 flex flex-col items-center gap-3 text-zinc-400">
                <Loader2 className="w-6 h-6 animate-spin text-amber-400" />
                <span className="text-sm">Classifying animations, stages & track counts...</span>
              </div>
            ) : (
              <div className="space-y-4">
              <SceneGraph
                scenes={scenes}
                selected={selectedRelFiles}
                onToggle={toggleScene}
                highlight={filteredScenes.length < scenes.length ? new Set(filteredScenes.map(s => s.key)) : null}
              />
              <div className="rounded-xl border border-zinc-800 overflow-hidden bg-zinc-900/40">
                <table className="w-full text-left border-collapse text-sm">
                  <thead className="bg-zinc-900/90 text-xs uppercase text-zinc-400 border-b border-zinc-800">
                    <tr>
                      <th className="py-2.5 px-3 w-10">
                        {(() => {
                          // every row the search shows: ticked selects them all, unticked clears them
                          const shown = filteredScenes.filter(s => !unportable(s))
                          const n = shown.filter(s => selectedRelFiles.has(s.key)).length
                          return (
                            <input
                              type="checkbox"
                              title="Select all / none"
                              className="accent-amber-500 cursor-pointer"
                              checked={shown.length > 0 && n === shown.length}
                              ref={el => el && (el.indeterminate = n > 0 && n < shown.length)}
                              onChange={() =>
                                setSelectedRelFiles(prev => {
                                  const next = new Set(prev)
                                  shown.forEach(s => (n === shown.length ? next.delete(s.key) : next.add(s.key)))
                                  return next
                                })
                              }
                            />
                          )
                        })()}
                      </th>
                      <th className="py-2.5 px-3 w-14">#</th>
                      <th className="py-2.5 px-3">Animation / Scene</th>
                      <th className="py-2.5 px-3 w-20">Actors</th>
                      <th className="py-2.5 px-3">Stages</th>
                      <th className="py-2.5 px-3 w-28">Tracks</th>
                      <th className="py-2.5 px-3">Tags</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-zinc-800/70">
                    {filteredScenes.map(sc => {
                      const checked = selectedRelFiles.has(sc.key)
                      const expanded = expandedScenes.has(sc.key)
                      return (
                        <React.Fragment key={sc.key}>
                          <tr
                            className={`transition ${unportable(sc) ? 'opacity-50' : 'hover:bg-zinc-800/40 cursor-pointer'} ${
                              checked ? 'bg-amber-500/5' : ''
                            }`}
                            onClick={() => !unportable(sc) && toggleScene(sc.key)}
                          >
                            <td className="py-2.5 px-3">
                              <input
                                type="checkbox"
                                checked={checked}
                                disabled={!!unportable(sc)}
                                onChange={() => {}}
                                className="accent-amber-500 w-4 h-4 rounded"
                              />
                            </td>
                            <td className="py-2.5 px-3 font-mono text-xs text-zinc-400">
                              {String(sc.index).padStart(3, '0')}
                            </td>
                            <td className="py-2.5 px-3">
                              <div className="font-medium text-zinc-100">{sc.name}</div>
                              {unportable(sc) && <div className="text-xs text-red-300">{unportable(sc)}</div>}
                              {!unportable(sc) && sc.warn && <div className="text-xs text-amber-300">⚠ {sc.warn}</div>}
                              <div className="text-xs font-mono text-zinc-500">{sc.id}</div>
                            </td>
                            <td className="py-2.5 px-3">
                              <span className="text-xs px-2 py-0.5 rounded bg-zinc-800 text-zinc-300">
                                {sc.actors_count}P
                              </span>
                            </td>
                            <td className="py-2.5 px-3">
                              <button
                                onClick={e => {
                                  e.stopPropagation()
                                  toggleExpand(sc.key)
                                }}
                                className="inline-flex items-center gap-1 text-xs px-2 py-1 rounded bg-zinc-800 hover:bg-zinc-700 text-zinc-200"
                              >
                                {expanded ? <ChevronDown className="w-3.5 h-3.5" /> : <ChevronRight className="w-3.5 h-3.5" />}
                                {sc.stage_count} stage{sc.stage_count === 1 ? '' : 's'}
                              </button>
                            </td>
                            <td className="py-2.5 px-3 font-mono text-xs text-zinc-300">
                              {sc.tracks?.length ? sc.tracks.join(', ') : '—'}
                            </td>
                            <td className="py-2.5 px-3">
                              <div className="flex flex-wrap gap-1 max-w-xs">
                                {(sc.tags || []).slice(0, 4).map(t => (
                                  <span key={t} className="text-[11px] px-1.5 py-0.5 rounded bg-zinc-800/80 text-zinc-400">
                                    {t}
                                  </span>
                                ))}
                                {sc.furniture && (
                                  <span className="text-[11px] px-1.5 py-0.5 rounded bg-sky-500/10 text-sky-300 border border-sky-500/20">
                                    {sc.furniture}
                                  </span>
                                )}
                              </div>
                            </td>
                          </tr>
                          {expanded && (
                            <tr className="bg-zinc-950/60">
                              <td colSpan={7} className="px-10 py-3">
                                <div className="space-y-1.5">
                                  {sc.stages.map(st => (
                                    <div key={st.stage} className="flex items-center gap-3 text-xs">
                                      <span className="font-mono px-1.5 py-0.5 rounded bg-zinc-800 text-amber-300">
                                        {st.stage}
                                      </span>
                                      <span className="font-medium text-zinc-200">{st.animation}</span>
                                      <span className="text-zinc-500">({st.playbackSpeed}x)</span>
                                      <span className="text-zinc-400 font-mono">{st.clips.join(' · ')}</span>
                                    </div>
                                  ))}
                                </div>
                              </td>
                            </tr>
                          )}
                        </React.Fragment>
                      )
                    })}
                  </tbody>
                </table>
              </div>
              </div>
            )}

            {/* Floating Bottom Action Bar */}
            <div className="fixed bottom-4 left-1/2 -translate-x-1/2 z-20 bg-zinc-900/95 backdrop-blur border border-zinc-700 rounded-2xl px-5 py-3 shadow-2xl flex items-center gap-6">
              <div className="text-sm">
                <span className="font-semibold text-amber-400">{selectedSceneList.length}</span> animation(s) selected
                <span className="text-zinc-400 ml-2">
                  ({selectedSceneList.reduce((acc, s) => acc + s.stage_count, 0)} stages)
                </span>
              </div>
              <button
                disabled={selectedSceneList.length === 0}
                onClick={() => setStep(3)}
                className="px-4 py-2 rounded-xl bg-amber-500 hover:bg-amber-400 disabled:opacity-40 disabled:cursor-not-allowed text-zinc-950 font-semibold text-sm flex items-center gap-1.5"
              >
                Next: Review Selection
                <ArrowRight className="w-4 h-4" />
              </button>
            </div>
          </div>
        )}

        {/* STEP 3: REVIEW & RETARGET */}
        {step === 3 && (
          <div className="space-y-5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-3">
                <button
                  onClick={() => setStep(2)}
                  className="p-2 rounded-lg bg-zinc-900 hover:bg-zinc-800 border border-zinc-800"
                >
                  <ArrowLeft className="w-4 h-4" />
                </button>
                <div>
                  <h2 className="text-lg font-semibold">3. Review Selection & Retarget to GLB</h2>
                  <p className="text-xs text-zinc-400">Remove any animation you do not want, then run Stages 1–3.</p>
                </div>
              </div>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-4 p-4 rounded-xl bg-zinc-900/60 border border-zinc-800">
              <div>
                <label className="block text-xs text-zinc-400 mb-1">Output Pack ID (letters, digits, _)</label>
                <input
                  value={packId}
                  onChange={e => setPackId(slugify(e.target.value))}
                  className="w-full px-3 py-2 text-sm font-mono bg-zinc-950 border border-zinc-800 rounded-lg focus:outline-none focus:border-amber-500"
                />
                {portedId && packId !== portedId && (
                  <p className="text-xs text-amber-300 mt-1">
                    Ported as <code>{portedId}</code>; Blender and Package keep using that until you retarget under the new name.
                  </p>
                )}
              </div>
              <div>
                <label className="block text-xs text-zinc-400 mb-1">Display Name in NightCityNet</label>
                <input
                  value={displayName}
                  onChange={e => setDisplayName(e.target.value)}
                  className="w-full px-3 py-2 text-sm bg-zinc-950 border border-zinc-800 rounded-lg focus:outline-none focus:border-amber-500"
                />
              </div>
            </div>

            <div className="rounded-xl border border-zinc-800 overflow-hidden bg-zinc-900/40">
              <table className="w-full text-left border-collapse text-sm">
                <thead className="bg-zinc-900 text-xs uppercase text-zinc-400 border-b border-zinc-800">
                  <tr>
                    <th className="py-2.5 px-3 w-14">#</th>
                    <th className="py-2.5 px-3">Animation</th>
                    <th className="py-2.5 px-3">Stages</th>
                    <th className="py-2.5 px-3 w-20 text-right">Remove</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-zinc-800/70">
                  {selectedSceneList.map(sc => (
                    <tr key={sc.key}>
                      <td className="py-2.5 px-3 font-mono text-xs text-zinc-400">{String(sc.index).padStart(3, '0')}</td>
                      <td className="py-2.5 px-3">
                        <div className="font-medium">{sc.name}</div>
                        <div className="text-xs font-mono text-zinc-500">{sc.id}</div>
                      </td>
                      <td className="py-2.5 px-3">
                        <div className="flex flex-wrap gap-1.5">
                          {sc.stages.map(st => (
                            <span key={st.stage} className="text-xs font-mono px-2 py-0.5 rounded bg-zinc-800 text-zinc-300">
                              {st.stage}: {st.animation}
                            </span>
                          ))}
                        </div>
                      </td>
                      <td className="py-2.5 px-3 text-right">
                        <button
                          onClick={() => toggleScene(sc.key)}
                          className="p-1.5 rounded-lg text-zinc-400 hover:text-red-400 hover:bg-red-500/10"
                          title="Remove from queue"
                        >
                          <Trash2 className="w-4 h-4" />
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>

            <div className="flex items-center justify-between gap-4">
              <button
                disabled={selectedSceneList.length === 0 || retargetJob?.status === 'running'}
                onClick={runRetarget}
                className="px-5 py-2.5 rounded-xl bg-amber-500 hover:bg-amber-400 disabled:opacity-40 text-zinc-950 font-semibold text-sm flex items-center gap-2"
              >
                {retargetJob?.status === 'running' ? (
                  <>
                    <Loader2 className="w-4 h-4 animate-spin" />
                    {retargetJob.stage}
                  </>
                ) : (
                  <>
                    <Play className="w-4 h-4" />
                    Next: Retarget Animations to GLB
                  </>
                )}
              </button>
            </div>

            {/* Blender Choice Prompt once retargeting completes */}
            {retargetPrompt && (
              <div className="p-5 rounded-xl bg-emerald-500/10 border border-emerald-500/30 space-y-3">
                <div className="flex items-center gap-2 text-emerald-300 font-semibold">
                  <CheckCircle2 className="w-5 h-5" />
                  Retargeting & GLB Assembly Complete!
                </div>
                <p className="text-sm text-zinc-300">
                  Would you like to fix poses in Blender, or skip straight to cooking & packaging all 9 skeletons?
                </p>
                <div className="flex flex-wrap gap-3 pt-1">
                  <button
                    onClick={async () => {
                      await loadWorkbench()
                      setStep(4)
                    }}
                    className="px-4 py-2 rounded-xl bg-amber-500 hover:bg-amber-400 text-zinc-950 font-semibold text-sm flex items-center gap-2"
                  >
                    <Wrench className="w-4 h-4" />
                    Edit in Blender
                  </button>
                  <button
                    onClick={() => {
                      setApplyBlender(false)
                      setStep(5)
                    }}
                    className="px-4 py-2 rounded-xl bg-zinc-800 hover:bg-zinc-700 border border-zinc-700 text-zinc-100 font-medium text-sm flex items-center gap-2"
                  >
                    <Package className="w-4 h-4" />
                    Skip Blender & Package Directly →
                  </button>
                </div>
              </div>
            )}

            {retargetJob?.status === 'failed' && (
              <div className="p-4 rounded-xl bg-red-500/10 border border-red-500/30 text-red-300 text-sm flex items-center gap-2">
                <XCircle className="w-5 h-5 shrink-0" />
                <span>Retargeting failed: {retargetJob.error}</span>
              </div>
            )}
          </div>
        )}

        {/* STEP 4: BLENDER WORKBENCH */}
        {step === 4 && (
          <div className="space-y-5">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="text-lg font-semibold">4. Edit in Blender</h2>
                <p className="text-xs text-zinc-400">
                  Open a stage, fix the poses, save in Blender, then send it back. Pick the men's and women's bodies
                  above each list; packaging still builds every body.
                </p>
              </div>
              <div className="flex items-center gap-2">
                <button
                  onClick={() => loadWorkbench()}
                  className="px-3 py-1.5 text-xs rounded-lg bg-zinc-900 hover:bg-zinc-800 border border-zinc-800 flex items-center gap-1.5"
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${loadingWorkbench ? 'animate-spin' : ''}`} />
                  Refresh Status
                </button>
                <button
                  onClick={() => {
                    setApplyBlender(true)
                    setStep(5)
                  }}
                  className="px-4 py-2 rounded-xl bg-amber-500 hover:bg-amber-400 text-zinc-950 font-semibold text-sm flex items-center gap-2"
                >
                  <Package className="w-4 h-4" />
                  Proceed to Cook & Package →
                </button>
              </div>
            </div>

            {workbenchScenes.length === 0 ? (
              <div className="p-10 rounded-xl border border-zinc-800 text-center text-zinc-400 text-sm">
                No stages found in manifest for <code className="text-zinc-200">{workId}</code>.
              </div>
            ) : (
              <div className="space-y-4">
                {blenderOnly && !workbenchScenes.some(sc => blenderOnly.has(sc.scene)) && (
                  <div className="p-10 rounded-xl border border-amber-700 text-center text-amber-200 text-sm">
                    None of the ticked scenes has an animation here. Go back to step 2 and tick another.
                  </div>
                )}
                {workbenchScenes.filter(sc => !blenderOnly || blenderOnly.has(sc.scene)).map(sc => (
                  <div key={sc.scene} className="rounded-xl border border-zinc-800 bg-zinc-900/50 overflow-hidden">
                    <div className="px-4 py-3 bg-zinc-900 border-b border-zinc-800 flex items-center justify-between">
                      <div className="flex items-center gap-3">
                        <span className="font-mono text-xs px-2 py-0.5 rounded bg-zinc-800 text-zinc-400">
                          #{String(sc.index).padStart(3, '0')}
                        </span>
                        <span className="font-semibold text-sm text-zinc-100">{sc.scene}</span>
                      </div>
                      <span className="text-xs text-zinc-400">{sc.stages.length} stage(s)</span>
                    </div>

                    <div className="divide-y divide-zinc-800/70">
                      {sc.error && (
                        <div className="p-3 text-xs text-red-300 bg-red-500/10">Cannot be opened: {sc.error}</div>
                      )}
                      {sc.stages.map(st => {
                        const key = `${sc.scene}:${st.stage}`
                        const isBusy = busyStage !== ''
                        const gifBusy = busyStage === `${key}|gif`
                        const mBody = maleBodies[key] || 'default'
                        const fBody = femaleBodies[key] || 'default'
                        // this stage as built on the chosen bodies (each choice is its own folder)
                        const v = st.variants?.[`${mBody}/${fBody}`] || { status: 'unedited', has_blend: false, deltas: [] }
                        const badge =
                          v.status === 'saved_pending'
                            ? 'bg-amber-500/15 text-amber-300 border-amber-500/30'
                            : v.status === 'applied'
                            ? 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30'
                            : v.status === 'opened'
                            ? 'bg-sky-500/15 text-sky-300 border-sky-500/30'
                            : 'bg-zinc-800 text-zinc-400 border-zinc-700'
                        const badgeText =
                          v.status === 'saved_pending'
                            ? 'Saved (not sent yet)'
                            : v.status === 'applied'
                            ? 'Sent back'
                            : v.status === 'opened'
                            ? 'Built'
                            : 'Not built'
                        const kindName = k => ({ default: 'default', big: 'big', massive: 'massive (Smasher)' }[k] || k)

                        return (
                          <div key={st.stage} className="p-4 flex flex-col gap-3">
                            <div className="flex flex-wrap items-center justify-between gap-3">
                              <div className="flex items-center gap-3">
                                <span className="font-mono text-xs px-2 py-1 rounded bg-zinc-800 text-amber-300 font-semibold">
                                  {st.stage}
                                </span>
                                {st.label && <span className="text-xs text-zinc-500">{st.label}</span>}
                                <span className={`text-xs px-2.5 py-0.5 rounded-full border ${badge}`}>{badgeText}</span>
                                <div className="text-xs text-zinc-400 font-mono">
                                  {st.roles.map(r => `${r.role} (${kindName(r.sex === 'f' ? fBody : mBody)})`).join(' · ')}
                                </div>
                              </div>

                              <div className="flex flex-wrap items-center gap-2">
                                {[
                                  ['m', 'Men', mBody, setMaleBodies, sc.male_kinds],
                                  ['f', 'Women', fBody, setFemaleBodies, sc.female_kinds],
                                ].map(([sex, label, value, set, kinds]) =>
                                  st.roles.some(r => r.sex === sex) && (kinds || []).length > 1 ? (
                                    <select
                                      key={sex}
                                      value={value}
                                      disabled={isBusy}
                                      onChange={e => set(prev => ({ ...prev, [key]: e.target.value }))}
                                      className="px-2.5 py-1.5 text-xs bg-zinc-950 border border-zinc-700 rounded-lg focus:outline-none focus:border-amber-500"
                                    >
                                      {kinds.map(k => (
                                        <option key={k} value={k}>
                                          {label}: {kindName(k)}
                                        </option>
                                      ))}
                                    </select>
                                  ) : null,
                                )}

                                {v.has_blend && (
                                  <button
                                    disabled={isBusy}
                                    onClick={() => checkStageEdits(sc.scene, st.stage, false)}
                                    className="px-3 py-1.5 text-xs rounded-lg bg-zinc-800 hover:bg-zinc-700 border border-zinc-700 flex items-center gap-1.5"
                                  >
                                    <Layers className="w-3.5 h-3.5" />
                                    Inspect Changes
                                  </button>
                                )}

                                <button
                                  disabled={isBusy}
                                  onClick={() => compareGif(sc.scene, st.stage)}
                                  title="Skyrim's bodies on the original clips beside ours, side and front"
                                  className="px-3 py-1.5 text-xs rounded-lg bg-zinc-800 hover:bg-zinc-700 border border-zinc-700 flex items-center gap-1.5"
                                >
                                  {gifBusy ? <Loader2 className="w-3.5 h-3.5 animate-spin text-amber-400" /> : <Film className="w-3.5 h-3.5" />}
                                  {gifBusy ? `Rendering GIF… ${gifSecs}s (about 30–60s)` : 'Skyrim vs Ours GIF'}
                                </button>
                                {gifBusy && (
                                  <button
                                    onClick={() => invoke('stop_gif').catch(fail)}
                                    title="Stop the render (and the stage build before it)"
                                    className="px-3 py-1.5 text-xs rounded-lg bg-red-900/60 hover:bg-red-800 border border-red-700 flex items-center gap-1.5"
                                  >
                                    <X className="w-3.5 h-3.5" />
                                    Stop
                                  </button>
                                )}

                                <button
                                  disabled={isBusy}
                                  onClick={() => openInBlender(sc.scene, st.stage)}
                                  className="px-3.5 py-1.5 text-xs font-semibold rounded-lg bg-amber-500 hover:bg-amber-400 disabled:opacity-50 text-zinc-950 flex items-center gap-1.5"
                                >
                                  {busyStage === key ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Box className="w-3.5 h-3.5" />}
                                  {v.has_blend ? 'Open in Blender' : 'Build & Open in Blender'}
                                </button>
                              </div>
                            </div>

                            {v.deltas?.length > 0 && (
                              <div className="p-2.5 rounded-lg bg-zinc-950 border border-zinc-800 font-mono text-[11px] text-zinc-300 space-y-0.5">
                                {v.deltas.map((ln, idx) => (
                                  <div key={idx}>{ln}</div>
                                ))}
                              </div>
                            )}
                          </div>
                        )
                      })}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        {/* STEP 5: COOK & PACKAGE */}
        {step === 5 && (
          <div className="space-y-5 max-w-3xl">
            <div>
              <h2 className="text-lg font-semibold">5. Cook & Package Final Mod Archive</h2>
              <p className="text-xs text-zinc-400">
                Cooks your animations onto Cyberpunk skeletons, builds NightCityNet scenes/workspots & AMM poses, and creates an installable zip under{' '}
                <code className="text-zinc-200">dist/</code>.
              </p>
            </div>

            <div className="p-5 rounded-xl bg-zinc-900/60 border border-zinc-800 space-y-4">
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                <div>
                  <label className="block text-xs text-zinc-400 mb-1">Pack ID (the one it was ported as)</label>
                  <input
                    value={workId}
                    readOnly
                    title="Packaged under the name it was ported as. To change it, change it on step 3 and retarget again."
                    className="w-full px-3 py-2 text-sm font-mono bg-zinc-900 text-zinc-400 border border-zinc-800 rounded-lg cursor-not-allowed"
                  />
                </div>
                <div>
                  <label className="block text-xs text-zinc-400 mb-1">Version (auto-bumps if exists)</label>
                  <input
                    value={version}
                    onChange={e => setVersion(e.target.value)}
                    className="w-full px-3 py-2 text-sm font-mono bg-zinc-950 border border-zinc-800 rounded-lg"
                  />
                </div>
              </div>

              <label className="flex items-start gap-3 p-3 rounded-lg bg-zinc-950 border border-zinc-800 cursor-pointer">
                <input
                  type="checkbox"
                  checked={allBodies}
                  onChange={e => setAllBodies(e.target.checked)}
                  className="mt-0.5 accent-amber-500 w-4 h-4"
                />
                <div>
                  <div className="text-sm font-medium text-zinc-100">Expand & Cook All 9 Skeletons (Recommended)</div>
                  <div className="text-xs text-zinc-400">
                    man_base, woman_base, player_man_skeleton, player_woman_skeleton, man_big, man_fat, man_massive, woman_big, woman_fat
                  </div>
                </div>
              </label>

              <label className="flex items-start gap-3 p-3 rounded-lg bg-zinc-950 border border-zinc-800 cursor-pointer">
                <input
                  type="checkbox"
                  checked={applyBlender}
                  onChange={e => setApplyBlender(e.target.checked)}
                  className="mt-0.5 accent-amber-500 w-4 h-4"
                />
                <div>
                  <div className="text-sm font-medium text-zinc-100">Use my saved Blender edits</div>
                  <div className="text-xs text-zinc-400">
                    Detects any modified <code className="text-zinc-300">scene.blend</code> files and patches their bone deltas before cooking.
                  </div>
                </div>
              </label>

              <button
                disabled={packageJob?.status === 'running'}
                onClick={runPackage}
                className="w-full py-3 rounded-xl bg-amber-500 hover:bg-amber-400 disabled:opacity-40 text-zinc-950 font-semibold text-sm flex items-center justify-center gap-2"
              >
                {packageJob?.status === 'running' ? (
                  <>
                    <Loader2 className="w-4 h-4 animate-spin" />
                    {packageJob.stage}
                  </>
                ) : (
                  <>
                    <Cpu className="w-4 h-4" />
                    Cook & Package Mod (.zip)
                  </>
                )}
              </button>
              {selectedPack?.format === 'edit' && (
                <div className="mt-3 p-3 rounded-xl bg-zinc-900/60 border border-zinc-800 space-y-2">
                  <div className="p-2 rounded-lg bg-zinc-950 border border-zinc-800 text-xs space-y-1">
                    <div className="flex items-center justify-between">
                      <span className="font-medium text-zinc-200">GitHub</span>
                      <button
                        disabled={gitHubBusy}
                        onClick={() => readGitHub()}
                        className="text-zinc-400 hover:text-zinc-200 disabled:opacity-40 flex items-center gap-1"
                      >
                        <RefreshCw className={`w-3 h-3 ${gitHubBusy ? 'animate-spin' : ''}`} /> Check
                      </button>
                    </div>
                    {!gitHub && <div className="text-zinc-500">Reading...</div>}
                    {gitHub?.user && <div className="text-zinc-400">Logged in as <code className="text-zinc-200">{gitHub.user}</code></div>}
                    {gitHub?.target && <div className="text-zinc-400">Pull request goes to <code className="text-zinc-200">{gitHub.target}</code></div>}
                    {gitHub?.push && (
                      <div className="text-zinc-400">
                        Pushed from <code className="text-zinc-200">{gitHub.push}</code>
                        {gitHub.mode === 'fork' && ' (your fork)'}
                        {gitHub.mode === 'direct' && ' (you can push here)'}
                      </div>
                    )}
                    {gitHub?.clone && <div className="text-zinc-500">Clone: <code>{gitHub.clone}</code></div>}
                    {gitHub?.note && <div className="text-amber-300">{gitHub.note}</div>}
                    {gitHub?.mode === 'needs_fork' && (
                      <button
                        disabled={gitHubBusy}
                        onClick={() => readGitHub(true)}
                        className="mt-1 px-3 py-1 rounded bg-sky-700 hover:bg-sky-600 disabled:opacity-40 text-zinc-100"
                      >
                        Set up my fork
                      </button>
                    )}
                  </div>
                  <input
                    value={prTitle}
                    onChange={e => setPrTitle(e.target.value)}
                    placeholder="Pull request title"
                    className="w-full px-3 py-2 text-sm bg-zinc-950 border border-zinc-800 rounded-lg focus:outline-none focus:border-amber-500"
                  />
                  <div className="flex gap-2">
                    <button
                      disabled={packageJob?.status === 'running'}
                      onClick={() => finishEdit(false)}
                      className="flex-1 py-2 rounded-lg bg-zinc-800 hover:bg-zinc-700 disabled:opacity-40 text-sm"
                    >
                      Update package locally
                    </button>
                    <button
                      disabled={packageJob?.status === 'running' || !['fork', 'direct'].includes(gitHub?.mode)}
                      onClick={() => finishEdit(true)}
                      className="flex-1 py-2 rounded-lg bg-sky-600 hover:bg-sky-500 disabled:opacity-40 text-sm"
                    >
                      Create PR
                    </button>
                  </div>
                  {packageJob?.result?.pr_url && (
                    <p className="text-xs text-sky-300">Pull request: <code>{packageJob.result.pr_url}</code></p>
                  )}
                  {packageJob?.result?.local && (
                    <p className="text-xs text-zinc-400">{packageJob.result.changed} file(s) changed in <code>{packageJob.result.folder}</code></p>
                  )}
                </div>
              )}
            </div>

            {packageJob?.status === 'done' && packageJob.result && (
              <div className="p-5 rounded-xl bg-emerald-500/10 border border-emerald-500/30 space-y-3">
                <div className="flex items-center gap-2 text-emerald-300 font-semibold text-base">
                  <CheckCircle2 className="w-5 h-5" />
                  Mod Packaged Successfully!
                </div>
                <div className="text-sm text-zinc-200 font-mono bg-zinc-950/80 px-3 py-2 rounded-lg border border-zinc-800">
                  {packageJob.result.zip_path} ({packageJob.result.size_mb} MB)
                </div>
                <div className="flex flex-wrap gap-3">
                  <button
                    onClick={openDistFolder}
                    className="px-4 py-2 rounded-xl bg-emerald-500 hover:bg-emerald-400 text-zinc-950 font-semibold text-sm flex items-center gap-2"
                  >
                    <FolderOpen className="w-4 h-4" />
                    Open dist/ Folder
                  </button>
                  <button
                    onClick={() => setStep(1)}
                    className="px-4 py-2 rounded-xl bg-zinc-800 hover:bg-zinc-700 text-zinc-100 text-sm font-medium"
                  >
                    Port Another Pack
                  </button>
                </div>
              </div>
            )}

            {packageJob?.status === 'failed' && (
              <div className="p-4 rounded-xl bg-red-500/10 border border-red-500/30 text-red-300 text-sm flex items-center gap-2">
                <XCircle className="w-5 h-5 shrink-0" />
                <span>Packaging failed: {packageJob.error}</span>
              </div>
            )}
          </div>
        )}
      </main>

      {/* Setup / Locations Modal */}
      {showSetup && settings && (
        <div className="fixed inset-0 z-50 bg-black/70 backdrop-blur-sm flex items-center justify-center p-4">
          <div className="w-full max-w-2xl rounded-2xl bg-zinc-900 border border-zinc-700 shadow-2xl overflow-hidden">
            <div className="px-5 py-4 border-b border-zinc-800 flex items-center justify-between">
              <div>
                <h3 className="text-base font-semibold text-white">Setup & Tool Locations</h3>
                <p className="text-xs text-zinc-400">Saved to <code className="text-zinc-300">build.local.json</code></p>
              </div>
              <button onClick={() => setShowSetup(false)} className="p-1.5 rounded-lg text-zinc-400 hover:text-white hover:bg-zinc-800">
                <X className="w-4 h-4" />
              </button>
            </div>
            <div className="p-5 space-y-3 max-h-[70vh] overflow-y-auto">
              {[
                ['game', 'Cyberpunk 2077 Folder'],
                ['skyrim_mods', 'Skyrim Mods Folder (MO2 mods)'],
                ['blender', 'Blender 4.5 Executable'],
                ['wolvenkit', 'WolvenKit.CLI.exe'],
                ['wolvenkit_cook', 'WolvenKit Cook Folder (8.20+)'],
                ['hkxc', 'hkxc.exe'],
                ['blender_hkx', 'blender-hkx.exe'],
                ['packs', 'Packs Output Folder'],
              ].map(([key, label]) => (
                <div key={key}>
                  <label className="block text-xs text-zinc-400 mb-1">{label}</label>
                  <input
                    value={settings[key] || ''}
                    onChange={e => setSettings(prev => ({ ...prev, [key]: e.target.value }))}
                    className="w-full px-3 py-1.5 text-xs font-mono bg-zinc-950 border border-zinc-800 rounded-lg focus:outline-none focus:border-amber-500"
                  />
                </div>
              ))}
            </div>
            <div className="px-5 py-3 border-t border-zinc-800 bg-zinc-950/60 flex items-center justify-between gap-3">
              <button
                disabled={savingSetup}
                onClick={runAutoDetect}
                className="px-3.5 py-2 text-xs rounded-lg bg-zinc-800 hover:bg-zinc-700 border border-zinc-700 flex items-center gap-1.5"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${savingSetup ? 'animate-spin' : ''}`} />
                Auto-Detect
              </button>
              <div className="flex items-center gap-2">
                <button
                  onClick={() => setShowSetup(false)}
                  className="px-3.5 py-2 text-xs rounded-lg bg-zinc-800 hover:bg-zinc-700 text-zinc-300"
                >
                  Close
                </button>
                <button
                  disabled={savingSetup}
                  onClick={saveSetup}
                  className="px-4 py-2 text-xs font-semibold rounded-lg bg-amber-500 hover:bg-amber-400 text-zinc-950 flex items-center gap-1.5"
                >
                  {savingSetup && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                  Save & Verify
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* Collapsible Live Console Drawer */}
      {showLogs && (
        <div className="border-t border-zinc-800 bg-zinc-950/95 sticky bottom-0 z-30">
          <div className="max-w-7xl mx-auto px-5 py-2 flex items-center justify-between border-b border-zinc-900">
            <span className="text-xs font-mono text-zinc-400 flex items-center gap-2">
              <Terminal className="w-3.5 h-3.5 text-amber-400" />
              Live Pipeline Output
            </span>
            <button onClick={() => setShowLogs(false)} className="text-xs text-zinc-500 hover:text-zinc-200">
              Hide
            </button>
          </div>
          <div className="max-w-7xl mx-auto px-5 py-3 h-48 overflow-y-auto font-mono text-xs text-zinc-300 space-y-0.5">
            {logs.length === 0 ? (
              <div className="text-zinc-600">No job output yet.</div>
            ) : (
              logs.map((ln, i) => (
                <div key={i} className={ln.startsWith('ERROR') ? 'text-red-400' : ln.startsWith('>') ? 'text-amber-300' : ''}>
                  {ln}
                </div>
              ))
            )}
            <div ref={logEndRef} />
          </div>
        </div>
      )}
    </div>
  )
}
