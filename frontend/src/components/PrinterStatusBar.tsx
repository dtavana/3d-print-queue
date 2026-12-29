import { useState } from 'react'
import * as Popover from '@radix-ui/react-popover'
import {
  Activity,
  AlertTriangle,
  Droplets,
  Fan,
  Gauge,
  Printer as PrinterIcon,
  Settings2,
  Thermometer,
  Wifi,
  WifiOff,
  Wrench,
} from 'lucide-react'
import { formatMinutes } from '@/lib/ams'
import type { AmsTray, Printer, PrinterLiveState } from '@/lib/types'
import { Button } from './ui/button'
import { Badge } from './ui/badge'

interface PrinterStatusBarProps {
  printers: Printer[]
  liveStates: Record<string, PrinterLiveState>
  onOpenSettings: () => void
}

const SPEED_LEVEL_LABELS: Record<number, string> = {
  1: 'Silent',
  2: 'Standard',
  3: 'Sport',
  4: 'Ludicrous',
}

function formatTempPair(
  current: number | null | undefined,
  target: number | null | undefined,
): string {
  if (current === null || current === undefined) return '—'
  if (target !== null && target !== undefined) {
    return `${Math.round(current)}° / ${Math.round(target)}°C`
  }
  return `${Math.round(current)}°C`
}

function formatPct(value: number | null | undefined): string {
  if (value === null || value === undefined) return '—'
  return `${value}%`
}

function formatNozzleSpec(live: PrinterLiveState): string | null {
  const parts: string[] = []
  if (live.nozzle_diameter) parts.push(`${live.nozzle_diameter}mm`)
  if (live.nozzle_type) {
    const label = live.nozzle_type
      .split(/[_\s]+/)
      .filter(Boolean)
      .map((w) => w.charAt(0).toUpperCase() + w.slice(1).toLowerCase())
      .join(' ')
    if (label) parts.push(label)
  }
  return parts.length > 0 ? parts.join(' ') : null
}

function formatAmsEnv(live: PrinterLiveState): string | null {
  const parts: string[] = []
  if (live.ams_humidity !== null && live.ams_humidity !== undefined) {
    parts.push(`Humidity ${live.ams_humidity}/5`)
  }
  if (live.ams_temp !== null && live.ams_temp !== undefined) {
    parts.push(`${live.ams_temp.toFixed(1)}°C`)
  }
  return parts.length > 0 ? parts.join(' · ') : null
}

function isTrayActive(tray: AmsTray, activeTrayId: string | null | undefined): boolean {
  if (!activeTrayId) return false
  if (tray.is_external) return activeTrayId === String(tray.tray_id)
  return activeTrayId === String((tray.ams_id ?? 0) * 4 + tray.tray_id)
}

function DetailRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-3 py-1">
      <span className="text-zinc-400">{label}</span>
      <span className="font-medium text-zinc-100 tabular-nums text-right">{value}</span>
    </div>
  )
}

export function PrinterStatusBar({
  printers,
  liveStates,
  onOpenSettings,
}: PrinterStatusBarProps) {
  const [detailsOpen, setDetailsOpen] = useState(false)
  const primary = printers[0]
  const live = primary ? (liveStates[primary.id] ?? primary.live) : null
  const speedLabel =
    live?.speed_level !== null && live?.speed_level !== undefined
      ? (SPEED_LEVEL_LABELS[live.speed_level] ?? null)
      : null
  const hmsAlerts = live?.hms_alerts ?? []
  const nozzleSpec = live ? formatNozzleSpec(live) : null
  const amsEnv = live ? formatAmsEnv(live) : null

  return (
    <div className="border-b border-zinc-800/80 bg-zinc-950/90">
      <div className="mx-auto flex max-w-[1600px] flex-wrap items-center justify-between gap-3 px-4 py-2.5 sm:px-6">
        {!primary ? (
          <div className="flex items-center gap-3 text-sm text-zinc-400">
            <PrinterIcon className="h-4 w-4 text-zinc-500" />
            <span>
              No printer connected yet — add your P2S LAN IP & Access Code for live AMS matching.
            </span>
            <Button variant="outline" size="sm" onClick={onOpenSettings}>
              Connect P2S
            </Button>
          </div>
        ) : (
          <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-5 gap-y-2">
            <div className="flex items-center gap-2.5">
              <div className="flex h-8 w-8 items-center justify-center rounded-lg border border-zinc-800 bg-zinc-900">
                <PrinterIcon className="h-4 w-4 text-emerald-400" />
              </div>
              <div className="leading-tight">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-medium text-zinc-100">{primary.name}</span>
                  <Badge variant="outline" className="py-0 text-[10px]">
                    {primary.model}
                  </Badge>
                  {live?.online ? (
                    <span className="inline-flex items-center gap-1 text-[11px] text-emerald-400">
                      <Wifi className="h-3 w-3" /> Online
                    </span>
                  ) : (
                    <span className="inline-flex items-center gap-1 text-[11px] text-zinc-500">
                      <WifiOff className="h-3 w-3" /> Offline
                    </span>
                  )}
                  {hmsAlerts.length > 0 && (
                    <button
                      type="button"
                      onClick={() => setDetailsOpen(true)}
                      className="inline-flex items-center gap-1 rounded-full border border-amber-500/30 bg-amber-500/15 px-2 py-0 text-[10px] font-medium text-amber-300 transition-colors hover:bg-amber-500/25 cursor-pointer"
                      title={`View ${hmsAlerts.length} HMS alert${hmsAlerts.length === 1 ? '' : 's'}`}
                    >
                      <AlertTriangle className="h-3 w-3" />
                      {hmsAlerts.length} HMS
                    </button>
                  )}
                </div>
                <div className="text-[11px] text-zinc-400">
                  <span>{live?.gcode_state ?? 'IDLE'}</span>
                </div>
              </div>
            </div>

            {live?.gcode_state === 'RUNNING' && (
              <div className="flex min-w-[200px] max-w-xs flex-1 flex-col gap-1">
                <div className="flex items-center justify-between gap-2 text-[11px]">
                  <span className="truncate font-medium text-zinc-200">
                    {live.subtask_name || live.gcode_file || 'Printing...'}
                  </span>
                  <span className="shrink-0 font-medium text-emerald-300 tabular-nums">
                    {live.mc_percent ?? 0}%
                    {formatMinutes(live.mc_remaining_time)
                      ? ` · ${formatMinutes(live.mc_remaining_time)} left`
                      : ''}
                  </span>
                </div>
                <div className="h-1.5 w-full overflow-hidden rounded-full bg-zinc-800">
                  <div
                    className="h-full rounded-full bg-emerald-500 transition-all"
                    style={{ width: `${Math.min(100, Math.max(0, live.mc_percent ?? 0))}%` }}
                  />
                </div>
                {live.layer_num !== null && live.layer_num !== undefined && (
                  <div className="text-[10px] text-zinc-400 tabular-nums">
                    Layer {live.layer_num}
                    {live.total_layer_num ? `/${live.total_layer_num}` : ''}
                  </div>
                )}
              </div>
            )}

            <div className="flex flex-wrap items-center gap-1.5">
              {(live?.ams_trays ?? []).map((tray) => {
                const active = isTrayActive(tray, live?.active_tray_id)
                return (
                  <div
                    key={tray.slot_label}
                    className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] ${
                      active
                        ? 'border-emerald-500/70 bg-emerald-950/30 ring-1 ring-emerald-400/60'
                        : 'border-zinc-800 bg-zinc-900'
                    }`}
                    title={`${tray.slot_label}: ${tray.name || tray.material}${tray.remain_pct !== null ? ` (${tray.remain_pct}%)` : ''}${active ? ' · Active' : ''}`}
                  >
                    <span
                      className="h-2.5 w-2.5 shrink-0 rounded-full border border-white/20"
                      style={{ backgroundColor: tray.color_hex ?? '#52525b' }}
                    />
                    <span className={active ? 'text-emerald-300' : 'text-zinc-500'}>
                      {tray.slot_label.replace(/^AMS\s+/, '')}
                    </span>
                    <span className="font-medium text-zinc-200">{tray.material}</span>
                    {tray.remain_pct !== null && (
                      <span className="text-zinc-500">{tray.remain_pct}%</span>
                    )}
                  </div>
                )
              })}
              {live?.external_spool &&
                (() => {
                  const active = isTrayActive(live.external_spool, live.active_tray_id)
                  return (
                    <div
                      className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] ${
                        active
                          ? 'border-emerald-500/70 bg-emerald-950/30 ring-1 ring-emerald-400/60'
                          : 'border-zinc-800 bg-zinc-900'
                      }`}
                      title={`External spool: ${live.external_spool.material}${active ? ' · Active' : ''}`}
                    >
                      <span
                        className="h-2.5 w-2.5 shrink-0 rounded-full border border-white/20"
                        style={{ backgroundColor: live.external_spool.color_hex ?? '#52525b' }}
                      />
                      <span className={active ? 'text-emerald-300' : 'text-zinc-500'}>EXT</span>
                      <span className="font-medium text-zinc-200">
                        {live.external_spool.material}
                      </span>
                    </div>
                  )
                })()}
              {live?.online && (live?.ams_trays ?? []).length === 0 && !live?.external_spool && (
                <span className="text-xs text-zinc-500">Waiting for AMS tray telemetry...</span>
              )}
            </div>
          </div>
        )}

        <div className="flex shrink-0 items-center gap-1.5">
          {primary && (
            <Popover.Root open={detailsOpen} onOpenChange={setDetailsOpen}>
              <Popover.Trigger asChild>
                <Button variant="outline" size="sm">
                  <Activity className="h-3.5 w-3.5" />
                  <span className="hidden sm:inline">Telemetry</span>
                </Button>
              </Popover.Trigger>
              <Popover.Portal>
                <Popover.Content
                  align="end"
                  sideOffset={8}
                  className="z-50 w-80 max-w-[calc(100vw-2rem)] rounded-xl border border-zinc-800 bg-zinc-950/95 p-4 text-xs text-zinc-200 shadow-2xl backdrop-blur"
                >
                  <div className="mb-3 flex items-center justify-between gap-2 border-b border-zinc-800/80 pb-2.5">
                    <div>
                      <div className="text-sm font-semibold text-zinc-100">{primary.name}</div>
                      <div className="text-[11px] text-zinc-400">
                        {primary.model} · {live?.gcode_state ?? 'IDLE'}
                      </div>
                    </div>
                    <Badge variant={live?.online ? 'success' : 'outline'}>
                      {live?.online ? 'Online' : 'Offline'}
                    </Badge>
                  </div>

                  {!live ? (
                    <p className="py-2 text-zinc-500">No live telemetry received yet.</p>
                  ) : (
                    <div className="space-y-3">
                      <section>
                        <div className="mb-1 flex items-center gap-1.5 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                          <Thermometer className="h-3 w-3" />
                          Temperatures
                        </div>
                        <div className="divide-y divide-zinc-900 rounded-lg border border-zinc-800/80 bg-zinc-900/40 px-3 py-1">
                          <DetailRow
                            label="Nozzle"
                            value={formatTempPair(live.nozzle_temper, live.nozzle_target_temper)}
                          />
                          <DetailRow
                            label="Bed"
                            value={formatTempPair(live.bed_temper, live.bed_target_temper)}
                          />
                          <DetailRow
                            label="Chamber"
                            value={formatTempPair(live.chamber_temper, null)}
                          />
                        </div>
                      </section>

                      <section>
                        <div className="mb-1 flex items-center gap-1.5 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                          <Fan className="h-3 w-3" />
                          Fans &amp; Speed
                        </div>
                        <div className="divide-y divide-zinc-900 rounded-lg border border-zinc-800/80 bg-zinc-900/40 px-3 py-1">
                          <DetailRow label="Cooling fan" value={formatPct(live.cooling_fan_pct)} />
                          <DetailRow label="Aux fan" value={formatPct(live.aux_fan_pct)} />
                          <DetailRow label="Chamber fan" value={formatPct(live.chamber_fan_pct)} />
                          <div className="flex items-center justify-between gap-3 py-1">
                            <span className="inline-flex items-center gap-1 text-zinc-400">
                              <Gauge className="h-3 w-3 text-zinc-500" />
                              Speed profile
                            </span>
                            <span className="font-medium text-zinc-100">
                              {speedLabel ?? '—'}
                            </span>
                          </div>
                        </div>
                      </section>

                      <section>
                        <div className="mb-1 flex items-center gap-1.5 text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                          <Wrench className="h-3 w-3" />
                          Hardware &amp; Environment
                        </div>
                        <div className="divide-y divide-zinc-900 rounded-lg border border-zinc-800/80 bg-zinc-900/40 px-3 py-1">
                          <DetailRow label="Nozzle" value={nozzleSpec ?? '—'} />
                          <div className="flex items-center justify-between gap-3 py-1">
                            <span className="inline-flex items-center gap-1 text-zinc-400">
                              <Droplets className="h-3 w-3 text-sky-400/80" />
                              AMS
                            </span>
                            <span className="font-medium text-zinc-100 tabular-nums text-right">
                              {amsEnv ?? '—'}
                            </span>
                          </div>
                          <div className="flex items-center justify-between gap-3 py-1">
                            <span className="inline-flex items-center gap-1 text-zinc-400">
                              <Wifi className="h-3 w-3 text-zinc-500" />
                              Wi-Fi signal
                            </span>
                            <span className="font-medium text-zinc-100 tabular-nums">
                              {live.wifi_signal ?? '—'}
                            </span>
                          </div>
                        </div>
                      </section>

                      {hmsAlerts.length > 0 && (
                        <section className="rounded-lg border border-amber-500/30 bg-amber-500/10 p-2.5">
                          <div className="mb-1.5 flex items-center gap-1.5 text-[10px] font-semibold uppercase tracking-wider text-amber-300">
                            <AlertTriangle className="h-3 w-3" />
                            HMS Alerts ({hmsAlerts.length})
                          </div>
                          <ul className="space-y-1 font-mono text-[11px] text-amber-200">
                            {hmsAlerts.map((code) => (
                              <li key={code}>{code}</li>
                            ))}
                          </ul>
                        </section>
                      )}
                    </div>
                  )}
                </Popover.Content>
              </Popover.Portal>
            </Popover.Root>
          )}

          <Button variant="ghost" size="sm" onClick={onOpenSettings}>
            <Settings2 className="h-4 w-4" />
            <span className="hidden sm:inline">Printers</span>
          </Button>
        </div>
      </div>
    </div>
  )
}
