import { Printer as PrinterIcon, Settings2, Thermometer, Wifi, WifiOff } from 'lucide-react'
import { formatMinutes } from '@/lib/ams'
import type { Printer, PrinterLiveState } from '@/lib/types'
import { Button } from './ui/button'
import { Badge } from './ui/badge'

interface PrinterStatusBarProps {
  printers: Printer[]
  liveStates: Record<string, PrinterLiveState>
  onOpenSettings: () => void
}

export function PrinterStatusBar({
  printers,
  liveStates,
  onOpenSettings,
}: PrinterStatusBarProps) {
  const primary = printers[0]
  const live = primary ? (liveStates[primary.id] ?? primary.live) : null

  return (
    <div className="border-b border-zinc-800/80 bg-zinc-950/90">
      <div className="mx-auto flex max-w-[1600px] flex-wrap items-center justify-between gap-3 px-4 py-2.5 sm:px-6">
        {!primary ? (
          <div className="flex items-center gap-3 text-sm text-zinc-400">
            <PrinterIcon className="h-4 w-4 text-zinc-500" />
            <span>No printer connected yet — add your P2S LAN IP & Access Code for live AMS matching.</span>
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
                <div className="flex items-center gap-2">
                  <span className="text-sm font-medium text-zinc-100">{primary.name}</span>
                  <Badge variant="outline" className="text-[10px] py-0">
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
                </div>
                <div className="flex items-center gap-3 text-[11px] text-zinc-400">
                  <span>{live?.gcode_state ?? 'IDLE'}</span>
                  {live?.nozzle_temper !== null && live?.nozzle_temper !== undefined && (
                    <span className="inline-flex items-center gap-0.5">
                      <Thermometer className="h-3 w-3 text-zinc-500" />
                      {Math.round(live.nozzle_temper)}°C / {Math.round(live.bed_temper ?? 0)}°C
                    </span>
                  )}
                </div>
              </div>
            </div>

            {live?.gcode_state === 'RUNNING' && (
              <div className="flex min-w-[200px] flex-1 max-w-xs flex-col gap-1">
                <div className="flex items-center justify-between text-[11px]">
                  <span className="truncate font-medium text-zinc-200">
                    {live.subtask_name || live.gcode_file || 'Printing...'}
                  </span>
                  <span className="shrink-0 pl-2 text-emerald-300 font-medium">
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
              </div>
            )}

            <div className="flex flex-wrap items-center gap-1.5">
              {(live?.ams_trays ?? []).map((tray) => (
                <div
                  key={tray.slot_label}
                  className="inline-flex items-center gap-1.5 rounded-full border border-zinc-800 bg-zinc-900 px-2.5 py-1 text-[11px]"
                  title={`${tray.slot_label}: ${tray.name || tray.material}${tray.remain_pct !== null ? ` (${tray.remain_pct}%)` : ''}`}
                >
                  <span
                    className="h-2.5 w-2.5 rounded-full border border-white/20 shrink-0"
                    style={{ backgroundColor: tray.color_hex ?? '#52525b' }}
                  />
                  <span className="text-zinc-500">{tray.slot_label.replace(/^AMS\s+/, '')}</span>
                  <span className="font-medium text-zinc-200">{tray.material}</span>
                  {tray.remain_pct !== null && (
                    <span className="text-zinc-500">{tray.remain_pct}%</span>
                  )}
                </div>
              ))}
              {live?.external_spool && (
                <div
                  className="inline-flex items-center gap-1.5 rounded-full border border-zinc-800 bg-zinc-900 px-2.5 py-1 text-[11px]"
                  title={`External spool: ${live.external_spool.material}`}
                >
                  <span
                    className="h-2.5 w-2.5 rounded-full border border-white/20 shrink-0"
                    style={{ backgroundColor: live.external_spool.color_hex ?? '#52525b' }}
                  />
                  <span className="text-zinc-500">EXT</span>
                  <span className="font-medium text-zinc-200">{live.external_spool.material}</span>
                </div>
              )}
              {live?.online && (live?.ams_trays ?? []).length === 0 && !live?.external_spool && (
                <span className="text-xs text-zinc-500">Waiting for AMS tray telemetry...</span>
              )}
            </div>
          </div>
        )}

        <Button variant="ghost" size="sm" onClick={onOpenSettings} className="shrink-0">
          <Settings2 className="h-4 w-4" />
          <span className="hidden sm:inline">Printers</span>
        </Button>
      </div>
    </div>
  )
}
