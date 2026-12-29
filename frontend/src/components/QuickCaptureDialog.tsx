import { useEffect, useState } from 'react'
import { Lightbulb, Link2, Loader2, Upload } from 'lucide-react'
import { api } from '@/lib/api'
import type { ItemPriority, ItemStage, PrintItem, ScrapedMetadata } from '@/lib/types'
import { Button } from './ui/button'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from './ui/dialog'
import { Input, Textarea } from './ui/input'
import { Tabs, TabsContent, TabsList, TabsTrigger } from './ui/controls'

interface QuickCaptureDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  onCreated: (item: PrintItem) => void
  initialShare?: { url: string; title: string; notes: string } | null
}

const MATERIAL_OPTIONS = ['PLA', 'PETG', 'TPU', 'ABS', 'ASA', 'PLA-CF']

export function QuickCaptureDialog({
  open,
  onOpenChange,
  onCreated,
  initialShare,
}: QuickCaptureDialogProps) {
  const [tab, setTab] = useState<'idea' | 'link' | 'file'>('idea')
  const [title, setTitle] = useState('')
  const [notes, setNotes] = useState('')
  const [stage, setStage] = useState<ItemStage>('idea')
  const [priority, setPriority] = useState<ItemPriority>('normal')
  const [quantity, setQuantity] = useState(1)
  const [tagsText, setTagsText] = useState('')
  const [material, setMaterial] = useState('')
  const [colorHex, setColorHex] = useState('#10b981')

  // Link state
  const [url, setUrl] = useState('')
  const [scraping, setScraping] = useState(false)
  const [preview, setPreview] = useState<ScrapedMetadata | null>(null)

  // File state
  const [selectedFile, setSelectedFile] = useState<File | null>(null)
  const [imageFile, setImageFile] = useState<File | null>(null)

  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (open && initialShare) {
      if (initialShare.url) {
        setTab('link')
        setUrl(initialShare.url)
      }
      if (initialShare.title) setTitle(initialShare.title)
      if (initialShare.notes) setNotes(initialShare.notes)
    }
  }, [open, initialShare])

  const resetForm = () => {
    setTitle('')
    setNotes('')
    setStage('idea')
    setPriority('normal')
    setQuantity(1)
    setTagsText('')
    setMaterial('')
    setUrl('')
    setPreview(null)
    setSelectedFile(null)
    setImageFile(null)
    setError(null)
  }

  const handleScrape = async () => {
    if (!url.trim()) return
    setScraping(true)
    setError(null)
    try {
      const data = await api.scrapeUrl(url.trim())
      setPreview(data)
      if (!title.trim() && data.title) setTitle(data.title)
      if (!notes.trim() && data.description) setNotes(data.description)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Failed to fetch link preview')
    } finally {
      setScraping(false)
    }
  }

  const parseTags = () =>
    tagsText
      .split(',')
      .map((t) => t.trim())
      .filter(Boolean)

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault()
    setError(null)

    const effectiveTitle =
      title.trim() ||
      (tab === 'file' && selectedFile
        ? selectedFile.name.replace(/\.(gcode\.)?3mf$|\.stl$|\.step$|\.stp$/i, '')
        : preview?.title || '')

    if (!effectiveTitle) {
      setError('Give your print a short title.')
      return
    }

    setSubmitting(true)
    try {
      let item = await api.createItem({
        title: effectiveTitle,
        notes: notes.trim(),
        stage: tab === 'file' ? 'ready' : stage,
        priority,
        quantity_target: Math.max(1, quantity),
        tags: parseTags(),
        source_url: tab === 'link' ? url.trim() || null : null,
        source_site: tab === 'link' ? (preview?.site ?? null) : null,
        thumbnail_url: tab === 'link' ? (preview?.image_url ?? null) : null,
        filaments: material ? [{ material, color_hex: colorHex }] : [],
      })

      if (tab === 'file' && selectedFile) {
        item = await api.uploadFile(item.id, selectedFile)
      } else if (tab === 'idea' && imageFile) {
        item = await api.uploadFile(item.id, imageFile)
      }

      onCreated(item)
      resetForm()
      onOpenChange(false)
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to save print')
    } finally {
      setSubmitting(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Queue a Print</DialogTitle>
          <DialogDescription>
            Capture a quick idea, paste a model link, or drop a .3mf/.stl/.step file.
          </DialogDescription>
        </DialogHeader>

        <Tabs value={tab} onValueChange={(v) => setTab(v as 'idea' | 'link' | 'file')}>
          <TabsList className="mb-4">
            <TabsTrigger value="idea">
              <Lightbulb className="h-3.5 w-3.5" /> Idea
            </TabsTrigger>
            <TabsTrigger value="link">
              <Link2 className="h-3.5 w-3.5" /> Link
            </TabsTrigger>
            <TabsTrigger value="file">
              <Upload className="h-3.5 w-3.5" /> File
            </TabsTrigger>
          </TabsList>

          <form onSubmit={handleSubmit} className="space-y-4">
            <TabsContent value="link" className="space-y-3 mt-0">
              <div className="flex gap-2">
                <Input
                  type="url"
                  placeholder="https://makerworld.com/en/models/..."
                  value={url}
                  onChange={(e) => setUrl(e.target.value)}
                />
                <Button
                  type="button"
                  variant="secondary"
                  onClick={handleScrape}
                  disabled={scraping || !url.trim()}
                >
                  {scraping ? <Loader2 className="h-4 w-4 animate-spin" /> : 'Fetch'}
                </Button>
              </div>
              {preview?.image_url && (
                <div className="flex items-center gap-3 rounded-lg border border-zinc-800 bg-zinc-900/60 p-2">
                  <img
                    src={preview.image_url}
                    alt="Preview"
                    className="h-14 w-20 rounded object-cover shrink-0"
                  />
                  <div className="min-w-0 text-xs">
                    <p className="truncate font-medium text-zinc-200">{preview.title}</p>
                    <p className="text-zinc-500 capitalize">{preview.site}</p>
                  </div>
                </div>
              )}
            </TabsContent>

            <TabsContent value="file" className="space-y-3 mt-0">
              <label className="flex cursor-pointer flex-col items-center justify-center rounded-xl border border-dashed border-zinc-700 bg-zinc-900/40 p-6 text-center transition-colors hover:border-emerald-500/60 hover:bg-zinc-900/70">
                <Upload className="mb-2 h-6 w-6 text-emerald-400" />
                <span className="text-sm font-medium text-zinc-200">
                  {selectedFile
                    ? selectedFile.name
                    : 'Drop or click to choose .3mf, .stl, or .step'}
                </span>
                <span className="mt-1 text-xs text-zinc-500">
                  .3mf files auto-extract thumbnails, plates, filaments & print time
                </span>
                <input
                  type="file"
                  accept=".3mf,.stl,.step,.stp"
                  className="hidden"
                  onChange={(e) => {
                    const f = e.target.files?.[0] ?? null
                    setSelectedFile(f)
                    if (f && !title.trim()) {
                      setTitle(f.name.replace(/\.(gcode\.)?3mf$|\.stl$|\.step$|\.stp$/i, ''))
                    }
                  }}
                />
              </label>
            </TabsContent>

            <TabsContent value="idea" className="space-y-3 mt-0">
              <div className="space-y-1.5">
                <label className="text-xs font-medium text-zinc-400">
                  Optional Reference Photo
                </label>
                <input
                  type="file"
                  accept="image/png,image/jpeg,image/webp"
                  onChange={(e) => setImageFile(e.target.files?.[0] ?? null)}
                  className="block w-full text-xs text-zinc-400 file:mr-3 file:rounded-md file:border file:border-zinc-700 file:bg-zinc-800 file:px-3 file:py-1.5 file:text-xs file:font-medium file:text-zinc-200 hover:file:bg-zinc-700"
                />
              </div>
            </TabsContent>

            <div className="space-y-3">
              <div>
                <label className="mb-1 block text-xs font-medium text-zinc-400">Title</label>
                <Input
                  placeholder="e.g. Under-desk headphone hook"
                  value={title}
                  onChange={(e) => setTitle(e.target.value)}
                />
              </div>

              <div>
                <label className="mb-1 block text-xs font-medium text-zinc-400">Notes</label>
                <Textarea
                  placeholder="Why you want it, dimensions, support notes..."
                  value={notes}
                  onChange={(e) => setNotes(e.target.value)}
                />
              </div>

              <div className="grid grid-cols-3 gap-2">
                <div>
                  <label className="mb-1 block text-xs font-medium text-zinc-400">Stage</label>
                  <select
                    value={tab === 'file' ? 'ready' : stage}
                    onChange={(e) => setStage(e.target.value as ItemStage)}
                    className="h-9 w-full rounded-lg border border-zinc-800 bg-zinc-900 px-2.5 text-sm text-zinc-100"
                  >
                    <option value="idea">Ideas</option>
                    <option value="ready">Ready</option>
                    <option value="printing">Printing</option>
                  </select>
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-zinc-400">Priority</label>
                  <select
                    value={priority}
                    onChange={(e) => setPriority(e.target.value as ItemPriority)}
                    className="h-9 w-full rounded-lg border border-zinc-800 bg-zinc-900 px-2.5 text-sm text-zinc-100"
                  >
                    <option value="low">Low</option>
                    <option value="normal">Normal</option>
                    <option value="high">High</option>
                  </select>
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-zinc-400">Quantity</label>
                  <Input
                    type="number"
                    min={1}
                    max={999}
                    value={quantity}
                    onChange={(e) => setQuantity(Math.max(1, Number(e.target.value) || 1))}
                  />
                </div>
              </div>

              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label className="mb-1 block text-xs font-medium text-zinc-400">
                    Preferred Material
                  </label>
                  <div className="flex gap-1.5">
                    <select
                      value={material}
                      onChange={(e) => setMaterial(e.target.value)}
                      className="h-9 flex-1 rounded-lg border border-zinc-800 bg-zinc-900 px-2 text-sm text-zinc-100"
                    >
                      <option value="">Any / from .3mf</option>
                      {MATERIAL_OPTIONS.map((m) => (
                        <option key={m} value={m}>
                          {m}
                        </option>
                      ))}
                    </select>
                    {material && (
                      <input
                        type="color"
                        value={colorHex}
                        onChange={(e) => setColorHex(e.target.value)}
                        className="h-9 w-9 cursor-pointer rounded-lg border border-zinc-800 bg-zinc-900 p-0.5"
                        title="Preferred filament color"
                      />
                    )}
                  </div>
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-zinc-400">
                    Tags (comma-separated)
                  </label>
                  <Input
                    placeholder="desk, functional"
                    value={tagsText}
                    onChange={(e) => setTagsText(e.target.value)}
                  />
                </div>
              </div>
            </div>

            {error && (
              <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-300">
                {error}
              </div>
            )}

            <div className="flex justify-end gap-2 pt-2">
              <Button type="button" variant="ghost" onClick={() => onOpenChange(false)}>
                Cancel
              </Button>
              <Button type="submit" disabled={submitting}>
                {submitting && <Loader2 className="h-4 w-4 animate-spin" />}
                Add to Queue
              </Button>
            </div>
          </form>
        </Tabs>
      </DialogContent>
    </Dialog>
  )
}
