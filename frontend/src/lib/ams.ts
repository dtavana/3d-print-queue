import type { AmsMatchSummary, ItemFilament, ItemStage, PrintItem, PrinterLiveState } from './types'

export const STAGES: { id: ItemStage; label: string; accent: string }[] = [
  { id: 'idea', label: 'Ideas', accent: 'text-stage-idea' },
  { id: 'ready', label: 'Ready', accent: 'text-stage-ready' },
  { id: 'printing', label: 'Printing', accent: 'text-stage-printing' },
  { id: 'done', label: 'Done', accent: 'text-stage-done' },
]

export function formatDuration(seconds: number | null | undefined): string | null {
  if (!seconds || seconds <= 0) return null
  const totalMinutes = Math.round(seconds / 60)
  const hours = Math.floor(totalMinutes / 60)
  const mins = totalMinutes % 60
  if (hours === 0) return `${mins}m`
  if (mins === 0) return `${hours}h`
  return `${hours}h ${mins}m`
}

export function formatMinutes(minutes: number | null | undefined): string | null {
  if (minutes === null || minutes === undefined || minutes <= 0) return null
  return formatDuration(minutes * 60)
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

export function formatAmsBadgeLabel(match: AmsMatchSummary): string {
  if (match.status === 'ready_exact') {
    const slots = match.matched_slots
      .map((s) => s.slot_label)
      .filter((s): s is string => Boolean(s))
    const unique = Array.from(new Set(slots)).map((s) => s.replace(/^AMS\s+/, ''))
    return unique.length > 0 ? `Ready · ${unique.join(', ')}` : 'AMS Ready'
  }
  if (match.status === 'ready_material') {
    return 'Material Ready'
  }
  if (match.status === 'swap_needed') {
    return 'Swap Needed'
  }
  return ''
}

export function normalizeMaterial(raw: string): string {
  const upper = raw.trim().toUpperCase()
  if (upper.includes('PLA-CF') || upper.includes('PLA CF')) {
    return 'PLA-CF'
  }
  if (upper.includes('PETG-CF') || upper.includes('PETG CF')) {
    return 'PETG-CF'
  }
  if (upper.includes('PA6') || upper.includes('PA-CF') || upper.includes('NYLON')) {
    return 'PA'
  }
  for (const prefix of ['PLA', 'PETG', 'TPU', 'ABS', 'ASA', 'PVA', 'PC']) {
    if (upper.startsWith(prefix)) {
      return prefix
    }
  }
  if (!upper) {
    return 'UNKNOWN'
  }
  return upper.split(/[^A-Z0-9-]/)[0] || upper
}

export function normalizeHexColor(raw: string | null | undefined): string | null {
  if (!raw) return null
  const trimmed = raw.trim().replace(/^#+/, '')
  if (/^[0-9a-fA-F]{6}$/.test(trimmed)) {
    return `#${trimmed.toUpperCase()}`
  }
  if (/^[0-9a-fA-F]{8}$/.test(trimmed)) {
    return `#${trimmed.slice(0, 6).toUpperCase()}`
  }
  return null
}

export function dedupeItemFilaments(filaments: ItemFilament[]): ItemFilament[] {
  if (filaments.length === 0) return []
  const itemLevel = filaments.filter((f) => f.plate_id === null)
  const candidates = itemLevel.length > 0 ? itemLevel : filaments

  const threeMfRows = candidates.filter((f) => f.source === '3mf')
  const threeMfKeys = threeMfRows.map(
    (f) => [normalizeMaterial(f.material), normalizeHexColor(f.color_hex)] as const,
  )

  const out: ItemFilament[] = []
  const seen3mf = new Set<string>()
  for (const f of threeMfRows) {
    const hex = normalizeHexColor(f.color_hex)
    const exactKey = `${f.material.trim().toUpperCase()}\0${hex ?? ''}`
    if (!seen3mf.has(exactKey)) {
      seen3mf.add(exactKey)
      out.push(f)
    }
  }

  const seenManual = new Set<string>()
  for (const f of candidates) {
    if (f.source === '3mf') continue
    const mMat = normalizeMaterial(f.material)
    const mHex = normalizeHexColor(f.color_hex)
    const superseded = threeMfKeys.some(
      ([tMat, tHex]) => tMat === mMat && (mHex === null || tHex === null || tHex === mHex),
    )
    if (superseded) continue
    const key = `${mMat}\0${mHex ?? ''}`
    if (!seenManual.has(key)) {
      seenManual.add(key)
      out.push(f)
    }
  }

  return out
}

export function isAmsReady(match: AmsMatchSummary): boolean {
  return match.status === 'ready_exact' || match.status === 'ready_material'
}

export interface FilterCriteria {
  query: string
  stage: ItemStage | 'all'
  tag: string | null
  amsReadyOnly: boolean
}

export function filterItems(items: PrintItem[], criteria: FilterCriteria): PrintItem[] {
  const q = criteria.query.trim().toLowerCase()
  return items.filter((item) => {
    if (criteria.stage !== 'all' && item.stage !== criteria.stage) {
      return false
    }
    if (criteria.tag && !item.tags.includes(criteria.tag)) {
      return false
    }
    if (criteria.amsReadyOnly && !isAmsReady(item.ams_match)) {
      return false
    }
    if (q) {
      const hay = [
        item.title,
        item.notes,
        item.source_site ?? '',
        ...item.tags,
        ...item.filaments.map((f) => f.material),
      ]
        .join(' ')
        .toLowerCase()
      if (!hay.includes(q)) return false
    }
    return true
  })
}

export function siteDisplayName(site: string | null): string {
  switch (site) {
    case 'makerworld':
      return 'MakerWorld'
    case 'printables':
      return 'Printables'
    case 'thingiverse':
      return 'Thingiverse'
    case 'thangs':
      return 'Thangs'
    default:
      return 'Link'
  }
}

export function parseShareParams(
  search: string,
): { url: string; title: string; notes: string } | null {
  const params = new URLSearchParams(search)
  const rawUrl = params.get('url') ?? ''
  const text = params.get('text') ?? ''
  const title = params.get('title') ?? ''
  const extractedUrl = rawUrl || text.match(/https?:\/\/\S+/)?.[0] || ''
  if (!extractedUrl && !title && !text) return null
  return {
    url: extractedUrl,
    title,
    notes: extractedUrl && text !== extractedUrl ? text.replace(extractedUrl, '').trim() : '',
  }
}

export function getAmsDrynessLabel(humidity: number | null | undefined): string | null {
  switch (humidity) {
    case 5:
      return 'Dry'
    case 4:
      return 'Good'
    case 3:
      return 'Moderate'
    case 2:
    case 1:
      return 'Wet'
    default:
      return null
  }
}

export function isAmsHumidityWarning(
  live: Pick<PrinterLiveState, 'ams_humidity' | 'ams_humidity_raw'>,
): boolean {
  const indexWarning =
    live.ams_humidity !== null && live.ams_humidity !== undefined && live.ams_humidity <= 2
  const rawWarning =
    live.ams_humidity_raw !== null &&
    live.ams_humidity_raw !== undefined &&
    live.ams_humidity_raw >= 50
  return indexWarning || rawWarning
}

export function formatAmsEnv(
  live: Pick<PrinterLiveState, 'ams_humidity' | 'ams_humidity_raw' | 'ams_temp'>,
): string | null {
  const parts: string[] = []
  const hasHumidity = live.ams_humidity !== null && live.ams_humidity !== undefined
  const hasRaw = live.ams_humidity_raw !== null && live.ams_humidity_raw !== undefined
  const label = getAmsDrynessLabel(live.ams_humidity)

  if (hasHumidity && hasRaw) {
    parts.push(
      label !== null ? `${label} (${live.ams_humidity_raw}%)` : `${live.ams_humidity_raw}%`,
    )
  } else if (hasHumidity) {
    parts.push(
      label !== null
        ? `${label} (${live.ams_humidity}/5 dryness)`
        : `${live.ams_humidity}/5 dryness`,
    )
  } else if (hasRaw) {
    parts.push(`${live.ams_humidity_raw}%`)
  }

  if (live.ams_temp !== null && live.ams_temp !== undefined) {
    parts.push(`${live.ams_temp.toFixed(1)}°C`)
  }

  return parts.length > 0 ? parts.join(' · ') : null
}
