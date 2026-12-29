import type { AmsTray, ItemStage, PrintItem, PrinterLiveState } from './types'

export interface PendingMove {
  stage: ItemStage
  position: number
  seq: number
  updated_at?: string
  completed_at?: string
}

function normalizeTray(tray: AmsTray) {
  return {
    a: tray.ams_id,
    t: tray.tray_id,
    m: tray.material ?? '',
    c: tray.color_hex ?? '',
    e: tray.is_external,
    s: tray.slot_label ?? '',
  }
}

export function amsStateSignature(state: PrinterLiveState | undefined): string {
  if (!state) return ''
  const sortedTrays = [...state.ams_trays]
    .sort((a, b) => (a.ams_id ?? -1) - (b.ams_id ?? -1) || a.tray_id - b.tray_id)
    .map(normalizeTray)
  const externalSpool = state.external_spool ? normalizeTray(state.external_spool) : null
  return JSON.stringify({ trays: sortedTrays, external: externalSpool })
}

export function applyPendingMoves(
  items: PrintItem[],
  pendingMoves: ReadonlyMap<string, PendingMove>,
): PrintItem[] {
  if (pendingMoves.size === 0) return items
  return items.map((item) => {
    const move = pendingMoves.get(item.id)
    if (!move) return item
    return {
      ...item,
      stage: move.stage,
      position: move.position,
      ...(move.updated_at !== undefined ? { updated_at: move.updated_at } : {}),
      ...(move.completed_at !== undefined ? { completed_at: move.completed_at } : {}),
    }
  })
}
