import React, { useMemo, useState } from 'react'

// A pack's scenes as a directed graph: an arrow from a scene to each scene it leads to (OStim navigations and
// auto advance). Columns are steps from a starting scene; click a box to select or unselect that scene.
const W = 190
const H = 26
const GAP_X = 70
const GAP_Y = 10

export default function SceneGraph({ scenes, selected, onToggle, highlight }) {
  const [open, setOpen] = useState(true)

  const layout = useMemo(() => {
    const byId = new Map(scenes.map(s => [s.id, s]))
    const edges = []
    for (const s of scenes) for (const g of s.goes || []) if (byId.has(g) && g !== s.id) edges.push([s.id, g])
    if (!edges.length) return null
    const incoming = new Map(scenes.map(s => [s.id, 0]))
    edges.forEach(([, b]) => incoming.set(b, incoming.get(b) + 1))
    const out = new Map(scenes.map(s => [s.id, []]))
    edges.forEach(([a, b]) => out.get(a).push(b))
    // column = shortest number of steps from a scene nothing leads to (a cycle with no start begins where it is met)
    const col = new Map()
    const walk = starts => {
      const q = starts.filter(id => !col.has(id))
      q.forEach(id => col.set(id, 0))
      while (q.length) {
        const id = q.shift()
        for (const b of out.get(id)) if (!col.has(b)) { col.set(b, col.get(id) + 1); q.push(b) }
      }
    }
    walk(scenes.filter(s => incoming.get(s.id) === 0).map(s => s.id))
    scenes.forEach(s => walk([s.id]))
    const cols = []
    scenes.forEach(s => (cols[col.get(s.id)] ||= []).push(s.id))
    const pos = new Map()
    cols.forEach((ids, c) => ids.forEach((id, r) => pos.set(id, { x: c * (W + GAP_X), y: r * (H + GAP_Y) })))
    const rows = Math.max(...cols.map(c => c.length))
    return { edges, pos, width: cols.length * (W + GAP_X) - GAP_X, height: rows * (H + GAP_Y) - GAP_Y }
  }, [scenes])

  if (!scenes.length) return null
  // no scene leads to another (SexLab): each scene as its own chain of stages
  if (!layout)
    return (
      <div className="rounded-xl border border-zinc-800 bg-zinc-900/40">
        <button onClick={() => setOpen(!open)} className="w-full text-left px-4 py-2.5 text-sm font-semibold flex justify-between">
          <span>How the scenes connect</span>
          <span className="text-zinc-500 text-xs">{open ? 'hide' : 'show'}</span>
        </button>
        {open && (
          <div className="overflow-auto max-h-[480px] p-4 border-t border-zinc-800 space-y-1.5">
            <p className="text-xs text-zinc-400 mb-2">
              This pack does not link one scene to another: each scene plays its own stages in order.
            </p>
            {scenes.map(s => {
              const on = selected.has(s.key)
              const dim = highlight && !highlight.has(s.key)
              return (
                <div
                  key={s.key}
                  onClick={() => !s.why_not && onToggle(s.key)}
                  title={s.why_not || s.id}
                  className={`flex items-center gap-1.5 text-[11px] ${s.why_not ? 'opacity-40' : 'cursor-pointer'} ${dim ? 'opacity-30' : ''}`}
                >
                  <span className={`w-56 shrink-0 truncate px-2 py-1 rounded border ${on ? 'border-amber-500 bg-amber-500/20 text-amber-300' : 'border-zinc-700 bg-zinc-900 text-zinc-300'}`}>
                    {s.name || s.id}
                  </span>
                  {s.stages.map((st, i) => (
                    <React.Fragment key={st.stage}>
                      {i > 0 && <span className="text-zinc-600">→</span>}
                      <span className="px-1.5 py-1 rounded bg-zinc-800 text-zinc-400 font-mono">{st.stage}</span>
                    </React.Fragment>
                  ))}
                </div>
              )
            })}
          </div>
        )}
      </div>
    )
  const relOf = new Map(scenes.map(s => [s.id, s.key]))

  return (
    <div className="rounded-xl border border-zinc-800 bg-zinc-900/40">
      <button onClick={() => setOpen(!open)} className="w-full text-left px-4 py-2.5 text-sm font-semibold flex justify-between">
        <span>How the scenes connect ({layout.edges.length} links)</span>
        <span className="text-zinc-500 text-xs">{open ? 'hide' : 'show'}</span>
      </button>
      {open && (
        <div className="overflow-auto max-h-[480px] p-4 border-t border-zinc-800">
          <svg width={layout.width + 20} height={layout.height + 20}>
            <defs>
              <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto">
                <path d="M0,0 L10,5 L0,10 z" fill="#71717a" />
              </marker>
            </defs>
            {layout.edges.map(([a, b], i) => {
              const p = layout.pos.get(a)
              const q = layout.pos.get(b)
              const back = q.x <= p.x
              const x1 = p.x + W
              const y1 = p.y + H / 2
              const x2 = back ? q.x + W : q.x
              const y2 = q.y + H / 2
              const d = back
                ? `M${x1},${y1} C${x1 + 50},${y1} ${x2 + 50},${y2} ${x2 + 2},${y2}`
                : `M${x1},${y1} C${x1 + GAP_X / 2},${y1} ${x2 - GAP_X / 2},${y2} ${x2 - 2},${y2}`
              return <path key={i} d={d} fill="none" stroke={back ? '#a16207' : '#52525b'} strokeWidth="1.2" markerEnd="url(#arrow)" />
            })}
            {scenes.map(s => {
              const p = layout.pos.get(s.id)
              const on = selected.has(relOf.get(s.id))
              const dim = highlight && !highlight.has(s.key)
              return (
                <g key={s.key} transform={`translate(${p.x},${p.y})`} onClick={() => !s.why_not && onToggle(s.key)} style={{ cursor: s.why_not ? 'not-allowed' : 'pointer', opacity: dim || s.why_not ? 0.35 : 1 }}>
                  <title>{`${s.name}\n${s.id}${s.error ? '\n' + s.error : ''}${s.why_not ? '\n' + s.why_not : ''}`}</title>
                  <rect width={W} height={H} rx="5" fill={on ? '#f59e0b33' : '#18181b'} stroke={s.error ? '#ef4444' : on ? '#f59e0b' : '#3f3f46'} />
                  <text x="8" y={H / 2 + 4} fontSize="11" fill={on ? '#fcd34d' : '#d4d4d8'}>
                    {s.id.length > 28 ? s.id.slice(0, 27) + '…' : s.id}
                  </text>
                </g>
              )
            })}
          </svg>
        </div>
      )}
    </div>
  )
}
