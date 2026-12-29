import type { CSSProperties } from 'react'
import type { DraggableAttributes, DraggableSyntheticListeners } from '@dnd-kit/core'
import { useSortable } from '@dnd-kit/sortable'
import { CSS } from '@dnd-kit/utilities'
import { Box, Clock, GripVertical, Layers, Link2 } from 'lucide-react'
import { formatAmsBadgeLabel, formatDuration, siteDisplayName } from '@/lib/ams'
import type { PrintItem } from '@/lib/types'
import { Badge } from './ui/badge'
import { cn } from '@/lib/utils'

interface PrintCardProps {
  item: PrintItem
  onSelect: (item: PrintItem) => void
  compact?: boolean
}

export interface PrintCardContentProps {
  item: PrintItem
  onSelect?: (item: PrintItem) => void
  compact?: boolean
  isDragging?: boolean
  isOverlay?: boolean
  cardRef?: (node: HTMLElement | null) => void
  style?: CSSProperties
  attributes?: DraggableAttributes
  listeners?: DraggableSyntheticListeners
}

export function PrintCardContent({
  item,
  onSelect,
  compact = false,
  isDragging = false,
  isOverlay = false,
  cardRef,
  style,
  attributes,
  listeners,
}: PrintCardContentProps) {
  const amsLabel = formatAmsBadgeLabel(item.ams_match)
  const duration = formatDuration(item.estimated_print_seconds)
  const uniqueFilaments = item.filaments.filter((f) => f.plate_id === null)
  const filamentList = uniqueFilaments.length > 0 ? uniqueFilaments : item.filaments.slice(0, 4)
  const has3mf = item.files.some((f) => f.file_type === '3mf')

  const amsVariant =
    item.ams_match.status === 'ready_exact'
      ? 'success'
      : item.ams_match.status === 'ready_material'
        ? 'info'
        : item.ams_match.status === 'swap_needed'
          ? 'warning'
          : 'outline'

  if (compact) {
    return (
      <div
        ref={cardRef}
        style={style}
        onClick={() => onSelect?.(item)}
        className={cn(
          'flex items-center gap-3 rounded-xl border border-border bg-card p-2.5 transition-colors hover:border-border-strong hover:bg-muted/40 cursor-pointer',
          isDragging && 'opacity-50',
        )}
      >
        <div className="h-12 w-12 shrink-0 overflow-hidden rounded-lg border border-border bg-muted flex items-center justify-center">
          {item.thumbnail_url ? (
            <img
              src={item.thumbnail_url}
              alt={item.title}
              draggable={false}
              className="h-full w-full object-cover"
            />
          ) : (
            <Box className="h-5 w-5 text-subtle-foreground" />
          )}
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <span className="truncate text-sm font-medium text-foreground">{item.title}</span>
            {item.priority === 'high' && <Badge variant="danger">High</Badge>}
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
            <span className="capitalize">{item.stage}</span>
            {item.quantity_target > 1 && (
              <span>
                {item.quantity_printed}/{item.quantity_target}
              </span>
            )}
            {duration && (
              <span className="inline-flex items-center gap-1">
                <Clock className="h-3 w-3" /> {duration}
              </span>
            )}
            {item.plates.length > 1 && (
              <span className="inline-flex items-center gap-1">
                <Layers className="h-3 w-3" /> {item.plates.length} plates
              </span>
            )}
          </div>
        </div>
        <div className="hidden sm:flex items-center gap-2">
          {filamentList.slice(0, 4).map((f) => (
            <span
              key={f.id}
              title={f.material}
              className="h-3 w-3 rounded-full border border-swatch-border"
              style={{ backgroundColor: f.color_hex ?? '#52525b' }}
            />
          ))}
          {amsLabel && <Badge variant={amsVariant}>{amsLabel}</Badge>}
        </div>
      </div>
    )
  }

  return (
    <div
      ref={cardRef}
      style={style}
      {...attributes}
      {...listeners}
      onClick={() => {
        if (!isDragging && !isOverlay) {
          onSelect?.(item)
        }
      }}
      className={cn(
        'group select-none rounded-xl border border-border bg-card overflow-hidden transition-all focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-primary',
        !isDragging &&
          !isOverlay &&
          'cursor-grab active:cursor-grabbing hover:border-border-strong',
        isDragging && !isOverlay && 'opacity-35 border-dashed border-emerald-500/50',
        isOverlay &&
          'w-full shadow-2xl shadow-black/50 ring-2 ring-emerald-500/50 opacity-95 scale-[1.02] cursor-grabbing',
      )}
    >
      {item.thumbnail_url ? (
        <div className="relative aspect-[16/10] w-full overflow-hidden border-b border-border/80 bg-muted">
          <img
            src={item.thumbnail_url}
            alt={item.title}
            draggable={false}
            className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-[1.02]"
            loading="lazy"
          />
          {item.priority === 'high' && (
            <Badge variant="danger" className="absolute left-2 top-2 backdrop-blur-xs">
              High
            </Badge>
          )}
          {item.quantity_target > 1 && (
            <Badge className="absolute right-2 top-2 border-transparent bg-media-badge text-media-badge-foreground backdrop-blur-xs">
              {item.quantity_printed}/{item.quantity_target}
            </Badge>
          )}
        </div>
      ) : null}

      <div className="p-3 space-y-2.5">
        <div className="flex items-start gap-2">
          <span
            aria-hidden="true"
            className="mt-0.5 rounded p-0.5 text-subtle-foreground touch-none shrink-0"
          >
            <GripVertical className="h-3.5 w-3.5" />
          </span>
          <div className="min-w-0 flex-1">
            <h3 className="line-clamp-2 text-sm font-medium leading-snug text-foreground">
              {item.title}
            </h3>
            {item.notes && (
              <p className="mt-1 line-clamp-2 text-xs text-muted-foreground">{item.notes}</p>
            )}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {amsLabel && <Badge variant={amsVariant}>{amsLabel}</Badge>}
          {!item.thumbnail_url && item.priority === 'high' && <Badge variant="danger">High</Badge>}
          {!item.thumbnail_url && item.quantity_target > 1 && (
            <Badge>
              {item.quantity_printed}/{item.quantity_target}
            </Badge>
          )}
          {has3mf && (
            <Badge variant="outline">
              <Box className="h-3 w-3" /> .3mf
            </Badge>
          )}
          {!has3mf && item.source_url && (
            <Badge variant="outline">
              <Link2 className="h-3 w-3" /> {siteDisplayName(item.source_site)}
            </Badge>
          )}
          {duration && (
            <Badge variant="outline">
              <Clock className="h-3 w-3" /> {duration}
            </Badge>
          )}
          {item.plates.length > 1 && (
            <Badge variant="outline">
              <Layers className="h-3 w-3" /> {item.plates.length}
            </Badge>
          )}
        </div>

        {(filamentList.length > 0 || item.tags.length > 0) && (
          <div className="flex items-center justify-between gap-2 pt-0.5">
            <div className="flex flex-wrap items-center gap-1">
              {filamentList.slice(0, 5).map((f) => (
                <span
                  key={f.id}
                  className="inline-flex items-center gap-1 rounded bg-secondary/70 px-1.5 py-0.5 text-[10px] text-secondary-foreground"
                  title={`${f.material}${f.color_hex ? ` (${f.color_hex})` : ''}`}
                >
                  <span
                    className="h-2 w-2 rounded-full border border-swatch-border"
                    style={{ backgroundColor: f.color_hex ?? '#52525b' }}
                  />
                  {f.material}
                </span>
              ))}
            </div>
            {item.tags.length > 0 && (
              <span className="truncate text-[10px] text-muted-foreground">#{item.tags[0]}</span>
            )}
          </div>
        )}
      </div>
    </div>
  )
}

function SortablePrintCard({
  item,
  onSelect,
}: {
  item: PrintItem
  onSelect: (item: PrintItem) => void
}) {
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({
    id: item.id,
    data: { type: 'item', stage: item.stage },
  })

  const style: CSSProperties = {
    transform: CSS.Transform.toString(transform),
    transition,
  }

  return (
    <PrintCardContent
      item={item}
      onSelect={onSelect}
      isDragging={isDragging}
      cardRef={setNodeRef}
      style={style}
      attributes={attributes}
      listeners={listeners}
    />
  )
}

export function PrintCard({ item, onSelect, compact = false }: PrintCardProps) {
  if (compact) {
    return <PrintCardContent item={item} onSelect={onSelect} compact />
  }
  return <SortablePrintCard item={item} onSelect={onSelect} />
}
