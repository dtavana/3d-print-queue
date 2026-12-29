import { useState } from 'react'
import {
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  ExternalLink,
  HelpCircle,
  Loader2,
  Trash2,
  Wifi,
  WifiOff,
} from 'lucide-react'
import { api } from '@/lib/api'
import { getPrinterModelInfo, PRINTER_MODELS } from '@/lib/printerModels'
import type { Printer, PrinterLiveState } from '@/lib/types'
import { Badge } from './ui/badge'
import { Button } from './ui/button'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from './ui/dialog'
import { Input } from './ui/input'

interface PrintersSettingsDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  printers: Printer[]
  liveStates: Record<string, PrinterLiveState>
  onRefresh: () => void
}

export function PrintersSettingsDialog({
  open,
  onOpenChange,
  printers,
  liveStates,
  onRefresh,
}: PrintersSettingsDialogProps) {
  const [name, setName] = useState('Bambu P2S')
  const [model, setModel] = useState('P2S')
  const [serial, setSerial] = useState('')
  const [lanIp, setLanIp] = useState('')
  const [accessCode, setAccessCode] = useState('')
  const [saving, setSaving] = useState(false)
  const [showHints, setShowHints] = useState(false)
  const [testingId, setTestingId] = useState<string | null>(null)
  const [testResult, setTestResult] = useState<Record<string, { ok: boolean; text: string }>>({})
  const [error, setError] = useState<string | null>(null)

  const selectedModel = getPrinterModelInfo(model)

  const handleAdd = async (e: React.FormEvent) => {
    e.preventDefault()
    setError(null)
    setSaving(true)
    try {
      await api.createPrinter({
        name: name.trim(),
        model: model.trim() || 'P2S',
        serial: serial.trim(),
        lan_ip: lanIp.trim(),
        access_code: accessCode.trim(),
      })
      setSerial('')
      setLanIp('')
      setAccessCode('')
      onRefresh()
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to add printer')
    } finally {
      setSaving(false)
    }
  }

  const handleTest = async (id: string) => {
    setTestingId(id)
    try {
      const res = await api.testPrinter(id)
      if (res.ok) {
        const trays = res.state?.ams_trays?.length ?? 0
        setTestResult((prev) => ({
          ...prev,
          [id]: {
            ok: true,
            text: `Connected! State: ${res.state?.gcode_state ?? 'IDLE'} · ${trays} AMS tray(s)`,
          },
        }))
      } else {
        setTestResult((prev) => ({
          ...prev,
          [id]: { ok: false, text: res.error || 'Connection failed' },
        }))
      }
    } catch (err) {
      setTestResult((prev) => ({
        ...prev,
        [id]: { ok: false, text: err instanceof Error ? err.message : 'Test failed' },
      }))
    } finally {
      setTestingId(null)
    }
  }

  const handleDelete = async (id: string) => {
    await api.deletePrinter(id)
    onRefresh()
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-xl">
        <DialogHeader>
          <DialogTitle>Printers & Live Telemetry</DialogTitle>
          <DialogDescription>
            Connects via local read-only MQTT (port 8883) — keep Bambu Cloud & Handy enabled (no
            LAN-only mode needed).
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-4">
          {printers.length > 0 && (
            <div className="space-y-2">
              {printers.map((p) => {
                const live = liveStates[p.id] ?? p.live
                const result = testResult[p.id]
                return (
                  <div
                    key={p.id}
                    className="rounded-xl border border-zinc-800 bg-zinc-900/60 p-3 space-y-2"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <div>
                        <div className="flex items-center gap-2">
                          <span className="text-sm font-medium text-zinc-100">{p.name}</span>
                          <Badge variant="outline">{p.model}</Badge>
                          {live?.online ? (
                            <Badge variant="success">
                              <Wifi className="h-3 w-3" /> Online
                            </Badge>
                          ) : (
                            <Badge variant="outline">
                              <WifiOff className="h-3 w-3" /> Offline
                            </Badge>
                          )}
                        </div>
                        <p className="mt-0.5 text-xs text-zinc-500">
                          {p.lan_ip} · Serial {p.serial} · Access Code{' '}
                          {p.has_access_code ? 'saved' : 'missing'}
                        </p>
                      </div>
                      <div className="flex items-center gap-1.5">
                        <Button
                          variant="secondary"
                          size="sm"
                          disabled={testingId === p.id}
                          onClick={() => handleTest(p.id)}
                        >
                          {testingId === p.id && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                          Test
                        </Button>
                        <Button
                          variant="ghost"
                          size="icon"
                          className="h-8 w-8 text-zinc-400 hover:text-red-400"
                          onClick={() => handleDelete(p.id)}
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </Button>
                      </div>
                    </div>
                    {result && (
                      <div
                        className={`flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs ${
                          result.ok
                            ? 'bg-emerald-500/10 text-emerald-300 border border-emerald-500/25'
                            : 'bg-red-500/10 text-red-300 border border-red-500/25'
                        }`}
                      >
                        {result.ok && <CheckCircle2 className="h-3.5 w-3.5 shrink-0" />}
                        <span>{result.text}</span>
                      </div>
                    )}
                  </div>
                )
              })}
            </div>
          )}

          <form
            onSubmit={handleAdd}
            className="space-y-3 rounded-xl border border-zinc-800 bg-zinc-900/40 p-4"
          >
            <h3 className="text-sm font-medium text-zinc-200">Add Printer</h3>
            <div className="grid grid-cols-2 gap-2">
              <Input
                placeholder="Name (e.g. Desk P2S)"
                value={name}
                onChange={(e) => setName(e.target.value)}
                required
              />
              <select
                aria-label="Printer model"
                value={model}
                onChange={(e) => setModel(e.target.value)}
                className="flex h-9 w-full rounded-lg border border-zinc-800 bg-zinc-900/90 px-3 py-1 text-sm text-zinc-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-emerald-500/50 disabled:cursor-not-allowed disabled:opacity-50"
              >
                {PRINTER_MODELS.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.label}
                  </option>
                ))}
              </select>
            </div>
            <div className="grid grid-cols-2 gap-2">
              <Input
                placeholder="LAN IP (e.g. 192.168.1.50)"
                value={lanIp}
                onChange={(e) => setLanIp(e.target.value)}
                required
              />
              <Input
                placeholder="Serial Number"
                className="uppercase font-mono"
                value={serial}
                onChange={(e) => setSerial(e.target.value.toUpperCase())}
                required
              />
            </div>
            <Input
              type="password"
              placeholder="LAN Access Code (stored write-only, never echoed)"
              value={accessCode}
              onChange={(e) => setAccessCode(e.target.value)}
              required
            />
            <div className="rounded-lg border border-zinc-800/80 bg-zinc-950/50">
              <button
                type="button"
                onClick={() => setShowHints((prev) => !prev)}
                className="flex w-full items-center justify-between gap-2 px-3 py-2 text-left text-xs font-medium text-zinc-300 hover:text-zinc-100 cursor-pointer"
                aria-expanded={showHints}
              >
                <span className="inline-flex items-center gap-1.5">
                  <HelpCircle className="h-3.5 w-3.5 text-zinc-400" />
                  Where do I find these? ({selectedModel.label})
                </span>
                {showHints ? (
                  <ChevronDown className="h-3.5 w-3.5 text-zinc-500" />
                ) : (
                  <ChevronRight className="h-3.5 w-3.5 text-zinc-500" />
                )}
              </button>
              {showHints && (
                <div className="space-y-1.5 border-t border-zinc-800/80 px-3 py-2.5 text-xs text-zinc-400">
                  <p>
                    <span className="font-medium text-zinc-200">LAN IP:</span> {selectedModel.lanIp}
                  </p>
                  <p>
                    <span className="font-medium text-zinc-200">Access Code:</span>{' '}
                    {selectedModel.accessCode}
                  </p>
                  <p>
                    <span className="font-medium text-zinc-200">Serial Number:</span>{' '}
                    {selectedModel.serial}
                  </p>
                  {selectedModel.note && (
                    <p className="rounded-md border border-amber-500/25 bg-amber-500/10 px-2 py-1.5 text-amber-200">
                      {selectedModel.note}
                    </p>
                  )}
                  <div className="flex flex-wrap items-center gap-3 pt-1">
                    <a
                      href={selectedModel.wikiUrl}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex items-center gap-1 text-emerald-400 hover:text-emerald-300 hover:underline"
                    >
                      {selectedModel.label === 'Other'
                        ? 'LAN Mode Wiki'
                        : `${selectedModel.label} Wiki`}
                      <ExternalLink className="h-3 w-3" />
                    </a>
                    <a
                      href={selectedModel.serialWikiUrl}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex items-center gap-1 text-emerald-400 hover:text-emerald-300 hover:underline"
                    >
                      Find Serial Number
                      <ExternalLink className="h-3 w-3" />
                    </a>
                    {selectedModel.label !== 'Other' && (
                      <a
                        href={selectedModel.lanWikiUrl}
                        target="_blank"
                        rel="noreferrer"
                        className="inline-flex items-center gap-1 text-emerald-400 hover:text-emerald-300 hover:underline"
                      >
                        LAN Only Guide
                        <ExternalLink className="h-3 w-3" />
                      </a>
                    )}
                  </div>
                </div>
              )}
            </div>
            {error && <p className="text-xs text-red-300">{error}</p>}
            <div className="flex justify-end">
              <Button type="submit" size="sm" disabled={saving}>
                {saving && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                Save Printer
              </Button>
            </div>
          </form>
        </div>
      </DialogContent>
    </Dialog>
  )
}
