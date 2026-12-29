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
    note: 'Blank code? Toggle LAN Only ON, copy, toggle OFF. Cloud & Handy stay active.',
  },
  {
    model: 'P1S / P1P',
    screenType: 'D-pad Display',
    lanIp: 'Settings → WLAN',
    accessCode: 'Settings → WLAN → LAN Only Mode',
    serial: 'Settings → Device Info (or sticker inside upper-right corner)',
    note: 'Leave LAN Only Mode OFF after copying the 8-character code.',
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
          <DialogDescription>Setup, Studio handoff, AMS matching, PWA capture.</DialogDescription>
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
                <p className="font-semibold text-emerald-300">LAN-only mode not required</p>
                <p className="text-zinc-300">
                  Connects over read-only local MQTT (
                  <code className="rounded bg-zinc-900 px-1 py-0.5 text-[11px] text-emerald-300">
                    :8883
                  </code>
                  ). Bambu Cloud and Handy stay active — Access Code is write-only.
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
                Serial also in <strong className="text-zinc-200">Handy</strong> (Settings → Firmware
                Version) or <strong className="text-zinc-200">Studio</strong> (Device → Update).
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
                <span>Open in Bambu Studio</span>
              </div>
              <p className="text-xs leading-relaxed text-zinc-300">
                Sends your <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px]">.3mf</code>{' '}
                straight to Bambu Studio via a 15-minute temporary link.
              </p>
              <ul className="list-disc space-y-1 pl-4 text-xs text-zinc-400">
                <li>
                  Browser blocked the app link? Use <strong>Download</strong> and open the file
                  manually.
                </li>
                <li>
                  Self-hosting behind an auth proxy? Allow{' '}
                  <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px] text-zinc-300">
                    /api/public/files/*
                  </code>{' '}
                  so Studio can fetch the link directly.
                </li>
              </ul>
            </div>

            <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3.5 space-y-2">
              <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                <Layers className="h-4 w-4 text-sky-400" />
                <span>.3mf Auto-Import</span>
              </div>
              <p className="text-xs leading-relaxed text-zinc-300">
                Upload a <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px]">.3mf</code>{' '}
                (sliced or unsliced) to pull thumbnails, plates, colors, and print time.
              </p>
              <ul className="list-disc space-y-1 pl-4 text-xs text-zinc-400">
                <li>
                  <strong className="text-zinc-200">Sliced .3mf:</strong> Includes per-plate print
                  time and filament weight.
                </li>
                <li>
                  <strong className="text-zinc-200">Unsliced .3mf:</strong> Shows plates, previews,
                  and assigned colors before slicing.
                </li>
              </ul>
            </div>

            <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-3.5 space-y-2.5">
              <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
                <Sparkles className="h-4 w-4 text-emerald-400" />
                <span>AMS Filament Matching</span>
              </div>
              <p className="text-xs leading-relaxed text-zinc-300">
                Compares each print&apos;s required material and color against loaded AMS trays and
                the external spool.
              </p>
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
                <div className="rounded-lg border border-zinc-800 bg-zinc-950/60 p-2.5 space-y-1.5">
                  <Badge variant="success">Ready</Badge>
                  <p className="text-[11px] leading-relaxed text-zinc-400">
                    Required material and matching color are loaded.
                  </p>
                </div>
                <div className="rounded-lg border border-zinc-800 bg-zinc-950/60 p-2.5 space-y-1.5">
                  <Badge variant="info">Material Ready</Badge>
                  <p className="text-[11px] leading-relaxed text-zinc-400">
                    Material is loaded, different color.
                  </p>
                </div>
                <div className="rounded-lg border border-zinc-800 bg-zinc-950/60 p-2.5 space-y-1.5">
                  <Badge variant="warning">Swap Needed</Badge>
                  <p className="text-[11px] leading-relaxed text-zinc-400">
                    Required material isn&apos;t loaded.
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
                Android PWA registers{' '}
                <code className="rounded bg-zinc-950 px-1 py-0.5 text-[11px] text-zinc-200">
                  /share
                </code>{' '}
                for MakerWorld, Printables, and Thingiverse links — Quick Capture opens pre-filled.
                iOS Safari lacks Share Target; copy the link and tap <strong>+</strong>.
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
                  anywhere outside an input to open Quick Capture.
                </span>
              </div>
            </div>
          </TabsContent>
        </Tabs>
      </DialogContent>
    </Dialog>
  )
}
