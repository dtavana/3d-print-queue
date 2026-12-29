import {
  BookOpen,
  Download,
  ExternalLink,
  Keyboard,
  Layers,
  Printer,
  Share2,
  ShieldCheck,
  Smartphone,
  Sparkles,
} from 'lucide-react'
import { Badge } from './ui/badge'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from './ui/dialog'
import { Tabs, TabsContent, TabsList, TabsTrigger } from './ui/controls'

interface DocsDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
}

interface PrinterModelGuide {
  model: string
  screenType: string
  lanIp: string
  accessCode: string
  serial: string
  note?: string
}

const PRINTER_GUIDES: PrinterModelGuide[] = [
  {
    model: 'P2S / P3C',
    screenType: 'Touchscreen',
    lanIp: 'Settings → LAN Only (or Network)',
    accessCode: 'Settings → LAN Only (8-char code)',
    serial: 'Settings → Device (Device & Serial Number)',
    note: 'If the Access Code appears blank, toggle LAN Only ON briefly to reveal and copy it, then toggle LAN Only back OFF so Bambu Cloud & Handy remain active.',
  },
  {
    model: 'P1S / P1P',
    screenType: 'D-pad Display',
    lanIp: 'Settings → WLAN',
    accessCode: 'Settings → WLAN → LAN Only Mode',
    serial: 'Settings → Device Info (or sticker inside upper-right corner)',
    note: 'You can leave LAN Only Mode OFF after reading the 8-character Access Code.',
  },
  {
    model: 'X1C / X1E / X2D / X3C',
    screenType: 'Touchscreen',
    lanIp: 'Settings → Network (or LAN Only)',
    accessCode: 'Settings → Network / LAN Only → Access Code',
    serial: 'Settings → Device Info (or sticker inside upper-right corner)',
  },
  {
    model: 'H2D / H2S / H2C / H3C',
    screenType: 'Touchscreen',
    lanIp: 'Settings → LAN Only (or Network)',
    accessCode: 'Settings → LAN Only (8-char code)',
    serial: 'Settings → Device (or sticker inside the right panel corner)',
  },
  {
    model: 'A1 / A1 mini / A2L',
    screenType: 'Touchscreen',
    lanIp: 'Settings → LAN Only (or WLAN)',
    accessCode: 'Settings → LAN Only (8-char code)',
    serial: 'Settings → Device (or sticker on the rear exterior)',
  },
]

export function DocsDialog({ open, onOpenChange }: DocsDialogProps) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <BookOpen className="h-5 w-5 text-emerald-400" />
            <span>PrintQueue Guide</span>
          </DialogTitle>
          <DialogDescription>
            Quick setup reference for connecting Bambu Lab printers, Bambu Studio handoff, AMS
            matching, and mobile capture.
          </DialogDescription>
        </DialogHeader>

        <Tabs defaultValue="printer-setup" className="space-y-4">
          <TabsList>
            <TabsTrigger value="printer-setup">
              <Printer className="h-3.5 w-3.5" />
              <span>Printer Setup</span>
            </TabsTrigger>
            <TabsTrigger value="studio-ams">
              <Sparkles className="h-3.5 w-3.5" />
              <span>Studio & AMS</span>
            </TabsTrigger>
            <TabsTrigger value="mobile-pwa">
              <Smartphone className="h-3.5 w-3.5" />
              <span>Mobile PWA</span>
            </TabsTrigger>
          </TabsList>

          {/* Tab 1: Printer Setup */}
          <TabsContent value="printer-setup" className="space-y-4 focus:outline-none">
            <div className="flex items-start gap-3 rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-3.5">
              <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-emerald-400" />
              <div className="space-y-1 text-xs leading-relaxed text-emerald-100/90">
                <p className="font-semibold text-emerald-300">LAN-only mode is NOT required</p>
                <p className="text-zinc-300">
                  PrintQueue connects over local read-only MQTT (TLS port{' '}
                  <code className="rounded bg-zinc-900 px-1 py-0.5 text-[11px] text-emerald-300">
                    8883
                  </code>
                  ). Keep <strong>Bambu Cloud</strong> and the <strong>Bambu Handy</strong> app
                  enabled — your LAN Access Code is stored write-only and never echoed back.
                </p>
              </div>
            </div>

            <div className="space-y-2.5">
              <h3 className="text-xs font-medium uppercase tracking-wide text-zinc-500">
                Find LAN IP, 8-Char Access Code & 15-Digit Serial
              </h3>
              <div className="space-y-2">
                {PRINTER_GUIDES.map((guide) => (
                  <div
                    key={guide.model}
                    className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3 space-y-2"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-sm font-semibold text-zinc-100">{guide.model}</span>
                      <Badge variant="outline">{guide.screenType}</Badge>
                    </div>
                    <dl className="grid grid-cols-1 gap-1.5 text-xs sm:grid-cols-3 sm:gap-2">
                      <div>
                        <dt className="text-[11px] text-zinc-500">LAN IP</dt>
                        <dd className="text-zinc-200">{guide.lanIp}</dd>
                      </div>
                      <div>
                        <dt className="text-[11px] text-zinc-500">Access Code</dt>
                        <dd className="text-zinc-200">{guide.accessCode}</dd>
                      </div>
                      <div>
                        <dt className="text-[11px] text-zinc-500">Serial Number</dt>
                        <dd className="text-zinc-200">{guide.serial}</dd>
                      </div>
                    </dl>
                    {guide.note && (
                      <p className="rounded-lg border border-amber-500/25 bg-amber-500/10 px-2.5 py-1.5 text-[11px] leading-relaxed text-amber-200">
                        {guide.note}
                      </p>
                    )}
                  </div>
                ))}
              </div>
            </div>

            <div className="rounded-xl border border-zinc-800 bg-zinc-900/30 p-3 text-xs text-zinc-400 space-y-2">
              <p>
                <strong className="text-zinc-200">Tip:</strong> You can also copy your Serial Number
                from <strong className="text-zinc-200">Bambu Handy</strong> (Settings → Firmware
                Version) or <strong className="text-zinc-200">Bambu Studio</strong> (Device →
                Update).
              </p>
              <div className="flex flex-wrap gap-3 pt-0.5">
                <a
                  href="https://wiki.bambulab.com/en/general/find-sn"
                  target="_blank"
                  rel="noreferrer"
                  className="inline-flex items-center gap-1 font-medium text-emerald-400 hover:text-emerald-300"
                >
                  <span>Official: Find Serial Number</span>
                  <ExternalLink className="h-3 w-3" />
                </a>
                <a
                  href="https://wiki.bambulab.com/en/home"
                  target="_blank"
                  rel="noreferrer"
                  className="inline-flex items-center gap-1 font-medium text-emerald-400 hover:text-emerald-300"
                >
                  <span>Bambu Lab Wiki</span>
                  <ExternalLink className="h-3 w-3" />
                </a>
              </div>
            </div>
          </TabsContent>

          {/* Tab 2: Studio & AMS */}
          <TabsContent value="studio-ams" className="space-y-3.5 focus:outline-none">
            <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3.5 space-y-2">
              <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                <Download className="h-4 w-4 text-emerald-400" />
                <span>One-Click Bambu Studio Handoff</span>
              </div>
              <p className="text-xs leading-relaxed text-zinc-300">
                Clicking <strong>Open in Bambu Studio</strong> signs a temporary{' '}
                <strong>15-minute HMAC-SHA256 URL</strong> under{' '}
                <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px] text-zinc-200">
                  /api/public/files/*
                </code>{' '}
                and opens it via{' '}
                <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px] text-zinc-200">
                  bambustudio://open?file=…
                </code>
                .
              </p>
              <ul className="list-disc space-y-1 pl-4 text-xs text-zinc-400">
                <li>
                  <strong className="text-zinc-200">Pangolin bypass (optional):</strong> Allow
                  unauthenticated access to{' '}
                  <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px] text-zinc-300">
                    /api/public/files/*
                  </code>{' '}
                  so Bambu Studio can fetch the{' '}
                  <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px] text-zinc-300">
                    .3mf
                  </code>{' '}
                  directly while still protected by expiring HMAC signatures.
                </li>
                <li>
                  <strong className="text-zinc-200">Download fallback:</strong> If your browser
                  blocks custom protocol links or your proxy requires session auth, use the{' '}
                  <strong>Download</strong> button next to it.
                </li>
              </ul>
            </div>

            <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3.5 space-y-2">
              <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                <Layers className="h-4 w-4 text-sky-400" />
                <span>.3mf Plate & Filament Extraction</span>
              </div>
              <p className="text-xs leading-relaxed text-zinc-300">
                Uploading a{' '}
                <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px]">.3mf</code>{' '}
                automatically extracts plate thumbnails, estimated print times, and filament
                requirements for both:
              </p>
              <ul className="list-disc space-y-1 pl-4 text-xs text-zinc-400">
                <li>
                  <strong className="text-zinc-200">Sliced files:</strong> Reads embedded{' '}
                  <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px] text-zinc-300">
                    Metadata/slice_info.config
                  </code>{' '}
                  and detects{' '}
                  <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px] text-zinc-300">
                    Metadata/plate_*.gcode
                  </code>{' '}
                  for accurate per-plate durations and weights.
                </li>
                <li>
                  <strong className="text-zinc-200">Unsliced Prepare files:</strong> Falls back to{' '}
                  <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px] text-zinc-300">
                    Metadata/model_settings.config
                  </code>{' '}
                  and{' '}
                  <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px] text-zinc-300">
                    project_settings.config
                  </code>{' '}
                  so you can inspect plates and colors before slicing.
                </li>
              </ul>
            </div>

            <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3.5 space-y-2.5">
              <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                <Sparkles className="h-4 w-4 text-emerald-400" />
                <span>CIELAB ΔE AMS Color Matching</span>
              </div>
              <p className="text-xs leading-relaxed text-zinc-300">
                Required filaments are normalized by material family (e.g.{' '}
                <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px]">PLA Basic</code> →{' '}
                <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px]">PLA</code>) and
                compared against live AMS trays and the external spool using perceptual{' '}
                <strong>CIELAB ΔE76</strong> color distance (stripping Bambu&apos;s alpha channel).
                Colors within <strong>ΔE ≤ 18</strong> count as an exact match.
              </p>
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
                <div className="rounded-lg border border-zinc-800 bg-zinc-950/60 p-2.5 space-y-1.5">
                  <Badge variant="success">Ready</Badge>
                  <p className="text-[11px] leading-relaxed text-zinc-400">
                    Every required material and close color (ΔE ≤ 18) is loaded now.
                  </p>
                </div>
                <div className="rounded-lg border border-zinc-800 bg-zinc-950/60 p-2.5 space-y-1.5">
                  <Badge variant="info">Material Ready</Badge>
                  <p className="text-[11px] leading-relaxed text-zinc-400">
                    Matching materials are loaded, but one or more colors differ.
                  </p>
                </div>
                <div className="rounded-lg border border-zinc-800 bg-zinc-950/60 p-2.5 space-y-1.5">
                  <Badge variant="warning">Swap Needed</Badge>
                  <p className="text-[11px] leading-relaxed text-zinc-400">
                    At least one required material is not currently loaded.
                  </p>
                </div>
              </div>
            </div>
          </TabsContent>

          {/* Tab 3: Mobile PWA */}
          <TabsContent value="mobile-pwa" className="space-y-3.5 focus:outline-none">
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3.5 space-y-2">
                <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                  <Smartphone className="h-4 w-4 text-zinc-300" />
                  <span>iOS Safari</span>
                </div>
                <ol className="list-decimal space-y-1 pl-4 text-xs text-zinc-300">
                  <li>Open PrintQueue in Safari.</li>
                  <li>
                    Tap the <strong>Share</strong> icon in the toolbar.
                  </li>
                  <li>
                    Scroll down and tap <strong>Add to Home Screen</strong>.
                  </li>
                  <li>
                    Tap <strong>Add</strong> to install as a standalone app.
                  </li>
                </ol>
              </div>

              <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3.5 space-y-2">
                <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                  <Smartphone className="h-4 w-4 text-emerald-400" />
                  <span>Android Chrome</span>
                </div>
                <ol className="list-decimal space-y-1 pl-4 text-xs text-zinc-300">
                  <li>Open PrintQueue in Chrome.</li>
                  <li>
                    Tap the <strong>⋮ menu</strong> in the top-right corner.
                  </li>
                  <li>
                    Tap <strong>Install app</strong> (or <strong>Add to Home screen</strong>).
                  </li>
                  <li>Confirm to enable system share integration.</li>
                </ol>
              </div>
            </div>

            <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3.5 space-y-2">
              <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                <Share2 className="h-4 w-4 text-sky-400" />
                <span>Share Links via /share Web Share Target</span>
              </div>
              <p className="text-xs leading-relaxed text-zinc-300">
                On Android, the installed PWA registers{' '}
                <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px] text-zinc-200">
                  /share
                </code>{' '}
                as a Web Share Target. Share any model link from <strong>MakerWorld</strong>,{' '}
                <strong>Printables</strong>, or <strong>Thingiverse</strong> straight to{' '}
                <strong>PrintQueue</strong> and Quick Capture opens pre-filled with the URL, title,
                and notes.
              </p>
              <p className="text-[11px] text-zinc-400">
                On iOS Safari, Home Screen apps do not expose Web Share Target — copy the link and
                tap the floating <strong>+</strong> button to paste it into Quick Capture.
              </p>
            </div>

            <div className="flex items-center justify-between gap-3 rounded-xl border border-zinc-800 bg-zinc-900/40 px-3.5 py-3">
              <div className="flex items-center gap-2.5 text-xs text-zinc-300">
                <Keyboard className="h-4 w-4 shrink-0 text-emerald-400" />
                <span>
                  <strong className="text-zinc-100">Desktop shortcut:</strong> Press{' '}
                  <kbd className="rounded border border-zinc-700 bg-zinc-950 px-1.5 py-0.5 font-mono text-[11px] text-zinc-200">
                    N
                  </kbd>{' '}
                  anywhere outside an input field to open Quick Capture.
                </span>
              </div>
            </div>
          </TabsContent>
        </Tabs>
      </DialogContent>
    </Dialog>
  )
}
