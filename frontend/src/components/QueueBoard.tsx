import {
  DndContext,
  PointerSensor,
  closestCorners,
  useDroppable,
  useSensor,
  useSensors,
  type DragEndEvent,
} from '@dnd-kit/core'
import { SortableContext, verticalListSortingStrategy } from '@dnd-kit/sortable'
import { STAGES } from '@/lib/ams'
import type { ItemStage, PrintItem } from '@/lib/types'
import { PrintCard } from './PrintCard'
import { cn } from '@/lib/utils'

interface QueueBoardProps {
  items: PrintItem[]
  onSelect: (item: PrintItem) => void
  onMoveItem: (itemId: string, newStage: ItemStage, newPosition: number) => void
}

function StageColumn({
  stage,
  label,
  accent,
  items,
  onSelect,
}: {
  stage: ItemStage
  label: string
  accent: string
  items: PrintItem[]
  onSelect: (item: PrintItem) => void
}) {
  const { setNodeRef, isOver } = useDroppable({
    id: `column:${stage}`,
    data: { stage },
  })

  return (
    <div
      ref={setNodeRef}
      className={cn(
        'flex min-h-[260px] flex-col rounded-2xl border border-zinc-800/80 bg-zinc-950/60 p-3 transition-colors',
        isOver && 'border-emerald-500/50 bg-emerald-500/5',
      )}
    >
      <div className="mb-3 flex items-center justify-between px-1">
        <div className="flex items-center gap-2">
          <h2 className={cn('text-sm font-semibold', accent)}>{label}</h2>
          <span className="rounded-full bg-zinc-800/90 px-2 py-0.5 text-[11px] font-medium text-zinc-400">
            {items.length}
          </span>
        </div>
      </div>

      <SortableContext items={items.map((i) => i.id)} strategy={verticalListSortingStrategy}>
        <div className="flex flex-1 flex-col gap-2.5">
          {items.length === 0 ? (
            <div className="flex flex-1 items-center justify-center rounded-xl border border-dashed border-zinc-800/80 p-6 text-center text-xs text-zinc-600">
              Drop prints here
            </div>
          ) : (
            items.map((item) => (
              <PrintCard key={item.id} item={item} onSelect={onSelect} />
            ))
          )}
        </div>
      </SortableContext>
    </div>
  )
}

export function QueueBoard({ items, onSelect, onMoveItem }: QueueBoardProps) {
  const sensors = useSensors(
    useSensor(PointerSensor, {
      activationConstraint: { distance: 6 },
    }),
  )

  const handleDragEnd = (event: DragEndEvent) => {
    const { active, over } = event
    if (!over || active.id === over.id) return

    const activeId = String(active.id)
    const overId = String(over.id)
    const activeItem = items.find((i) => i.id === activeId)
    if (!activeItem) return

    let targetStage: ItemStage = activeItem.stage
    let targetPosition = activeItem.position

    if (overId.startsWith('column:')) {
      targetStage = overId.replace('column:', '') as ItemStage
      const colItems = items.filter((i) => i.stage === targetStage && i.id !== activeId)
      targetPosition =
        colItems.length > 0 ? Math.max(...colItems.map((i) => i.position)) + 1000 : 1000
    } else {
      const overItem = items.find((i) => i.id === overId)
      if (!overItem) return
      targetStage = overItem.stage
      const colItems = items
        .filter((i) => i.stage === targetStage && i.id !== activeId)
        .sort((a, b) => a.position - b.position)
      const overIdx = colItems.findIndex((i) => i.id === overId)
      if (overIdx <= 0) {
        targetPosition = (colItems[0]?.position ?? 1000) / 2
      } else {
        targetPosition = (colItems[overIdx - 1].position + colItems[overIdx].position) / 2
      }
    }

    onMoveItem(activeId, targetStage, targetPosition)
  }

  return (
    <DndContext sensors={sensors} collisionDetection={closestCorners} onDragEnd={handleDragEnd}>
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-4">
        {STAGES.map((stage) => {
          const colItems = items
            .filter((i) => i.stage === stage.id)
            .sort((a, b) => a.position - b.position)
          return (
            <StageColumn
              key={stage.id}
              stage={stage.id}
              label={stage.label}
              accent={stage.accent}
              items={colItems}
              onSelect={onSelect}
            />
          )
        })}
      </div>
    </DndContext>
  )
}
