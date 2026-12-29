import { useCallback, useEffect, useRef, useState } from 'react'
import {
  DndContext,
  DragOverlay,
  KeyboardSensor,
  MouseSensor,
  TouchSensor,
  closestCorners,
  defaultDropAnimationSideEffects,
  pointerWithin,
  useDroppable,
  useSensor,
  useSensors,
  type CollisionDetection,
  type DragEndEvent,
  type DragOverEvent,
  type DragStartEvent,
  type DropAnimation,
} from '@dnd-kit/core'
import {
  SortableContext,
  arrayMove,
  sortableKeyboardCoordinates,
  verticalListSortingStrategy,
} from '@dnd-kit/sortable'
import { STAGES } from '@/lib/ams'
import type { ItemStage, PrintItem } from '@/lib/types'
import { PrintCard, PrintCardContent } from './PrintCard'
import { cn } from '@/lib/utils'

interface QueueBoardProps {
  items: PrintItem[]
  onSelect: (item: PrintItem) => void
  onMoveItem: (itemId: string, newStage: ItemStage, newPosition: number) => void
}

export interface DragOrigin {
  stage: ItemStage
  index: number
}

export interface DropMoveResult {
  itemId: string
  stage: ItemStage
  position: number
}

const VALID_STAGES = new Set<ItemStage>(STAGES.map((s) => s.id))

const DROP_ANIMATION: DropAnimation = {
  sideEffects: defaultDropAnimationSideEffects({
    styles: {
      active: {
        opacity: '0.35',
      },
    },
  }),
}

function sortStageItems(a: PrintItem, b: PrintItem): number {
  return a.position - b.position || b.created_at.localeCompare(a.created_at)
}

function parseColumnStage(id: string): ItemStage | null {
  if (!id.startsWith('column:')) return null
  const stage = id.slice('column:'.length) as ItemStage
  return VALID_STAGES.has(stage) ? stage : null
}

function getContainerStage(items: readonly PrintItem[], id: string): ItemStage | null {
  const columnStage = parseColumnStage(id)
  if (columnStage) return columnStage
  return items.find((i) => i.id === id)?.stage ?? null
}

/**
 * Computes the floating-point sort position for an item at `finalIndex` within `colItems`.
 * `colItems` must already include the moved item at `finalIndex`.
 */
export function computePositionForIndex(
  colItems: readonly PrintItem[],
  finalIndex: number,
): number {
  const len = colItems.length
  if (len <= 1) return 1000
  if (finalIndex <= 0) return colItems[1].position - 1000
  if (finalIndex >= len - 1) return colItems[finalIndex - 1].position + 1000
  return (colItems[finalIndex - 1].position + colItems[finalIndex + 1].position) / 2
}

/**
 * Returns a new items array with `activeId` moved into the target stage for live drag preview.
 * Returns the exact same `items` reference if no cross-column move is needed.
 */
export function previewCrossColumnMove(
  items: PrintItem[],
  activeId: string,
  overId: string,
  isBelowOverItem = false,
): PrintItem[] {
  if (!overId || activeId === overId) return items

  const activeItem = items.find((i) => i.id === activeId)
  if (!activeItem) return items

  const targetStage = getContainerStage(items, overId)
  if (!targetStage || activeItem.stage === targetStage) return items

  const destItems = items
    .filter((i) => i.stage === targetStage && i.id !== activeId)
    .sort(sortStageItems)

  let insertIndex = destItems.length
  if (!overId.startsWith('column:')) {
    const overIndex = destItems.findIndex((i) => i.id === overId)
    if (overIndex !== -1) {
      insertIndex = overIndex + (isBelowOverItem ? 1 : 0)
    }
  }

  const nextCol = [...destItems.slice(0, insertIndex), activeItem, ...destItems.slice(insertIndex)]
  const nextPosition = computePositionForIndex(nextCol, insertIndex)

  return items.map((item) =>
    item.id === activeId ? { ...item, stage: targetStage, position: nextPosition } : item,
  )
}

/**
 * Resolves the final `{ itemId, stage, position }` move on drop, or `null` if the drop is a no-op.
 */
export function resolveDropMove(
  items: readonly PrintItem[],
  activeId: string,
  overId: string,
  origin?: DragOrigin | null,
): DropMoveResult | null {
  if (!overId) return null

  const activeItem = items.find((i) => i.id === activeId)
  if (!activeItem) return null

  const targetStage = getContainerStage(items, overId)
  if (!targetStage) return null

  const currentColItems = items.filter((i) => i.stage === targetStage).sort(sortStageItems)
  const oldIndex = currentColItems.findIndex((i) => i.id === activeId)

  const effectiveOrigin: DragOrigin | null =
    origin !== undefined
      ? origin
      : {
          stage: activeItem.stage,
          index: items
            .filter((i) => i.stage === activeItem.stage)
            .sort(sortStageItems)
            .findIndex((i) => i.id === activeId),
        }

  let nextColItems = currentColItems
  let finalIndex = oldIndex

  if (overId === `column:${targetStage}`) {
    if (oldIndex === -1) {
      nextColItems = [...currentColItems, activeItem]
      finalIndex = nextColItems.length - 1
    }
  } else if (overId === activeId) {
    if (oldIndex === -1) return null
    finalIndex = oldIndex
  } else {
    const overIndex = currentColItems.findIndex((i) => i.id === overId)
    if (overIndex === -1) return null

    if (oldIndex !== -1) {
      nextColItems = arrayMove(currentColItems, oldIndex, overIndex)
      finalIndex = overIndex
    } else {
      nextColItems = [
        ...currentColItems.slice(0, overIndex),
        activeItem,
        ...currentColItems.slice(overIndex),
      ]
      finalIndex = overIndex
    }
  }

  if (
    effectiveOrigin &&
    targetStage === effectiveOrigin.stage &&
    finalIndex === effectiveOrigin.index
  ) {
    return null
  }

  return {
    itemId: activeId,
    stage: targetStage,
    position: computePositionForIndex(nextColItems, finalIndex),
  }
}

function StageColumn({
  stage,
  label,
  accent,
  items,
  isDropTarget,
  onSelect,
}: {
  stage: ItemStage
  label: string
  accent: string
  items: PrintItem[]
  isDropTarget: boolean
  onSelect: (item: PrintItem) => void
}) {
  const { setNodeRef, isOver } = useDroppable({
    id: `column:${stage}`,
    data: { type: 'column', stage },
  })

  const highlighted = isOver || isDropTarget

  return (
    <div
      ref={setNodeRef}
      data-stage={stage}
      className={cn(
        'flex min-h-[260px] flex-col rounded-2xl border border-border/80 bg-column p-3 transition-colors',
        highlighted && 'border-emerald-500/60 bg-success-surface/60',
      )}
    >
      <div className="mb-3 flex items-center justify-between px-1">
        <div className="flex items-center gap-2">
          <h2 className={cn('text-sm font-semibold', accent)}>{label}</h2>
          <span className="rounded-full bg-secondary px-2 py-0.5 text-[11px] font-medium text-muted-foreground">
            {items.length}
          </span>
        </div>
      </div>

      <SortableContext
        id={stage}
        items={items.map((i) => i.id)}
        strategy={verticalListSortingStrategy}
      >
        <div className="flex flex-1 flex-col gap-2.5">
          {items.length === 0 ? (
            <div
              className={cn(
                'flex flex-1 items-center justify-center rounded-xl border border-dashed border-border p-6 text-center text-xs text-subtle-foreground transition-colors',
                highlighted && 'border-emerald-500/60 bg-emerald-500/5 text-primary-text',
              )}
            >
              Empty
            </div>
          ) : (
            items.map((item) => <PrintCard key={item.id} item={item} onSelect={onSelect} />)
          )}
        </div>
      </SortableContext>
    </div>
  )
}

export function QueueBoard({ items, onSelect, onMoveItem }: QueueBoardProps) {
  const [activeId, setActiveId] = useState<string | null>(null)
  const [activeOverStage, setActiveOverStage] = useState<ItemStage | null>(null)
  const [draftItems, setDraftItems] = useState<PrintItem[] | null>(null)
  const dragOriginRef = useRef<DragOrigin | null>(null)
  const suppressClickRef = useRef(false)
  const suppressTimerRef = useRef<number | null>(null)

  useEffect(() => {
    return () => {
      if (suppressTimerRef.current !== null) {
        window.clearTimeout(suppressTimerRef.current)
      }
    }
  }, [])

  const sensors = useSensors(
    useSensor(MouseSensor, {
      activationConstraint: { distance: 6 },
    }),
    useSensor(TouchSensor, {
      activationConstraint: { delay: 250, tolerance: 5 },
    }),
    useSensor(KeyboardSensor, {
      coordinateGetter: sortableKeyboardCoordinates,
    }),
  )

  const collisionDetection: CollisionDetection = useCallback((args) => {
    const pointerCollisions = pointerWithin(args)
    if (pointerCollisions.length > 0) {
      return pointerCollisions
    }
    return closestCorners(args)
  }, [])

  const clearDragState = useCallback(() => {
    setActiveId(null)
    setActiveOverStage(null)
    setDraftItems(null)
    dragOriginRef.current = null
    if (suppressTimerRef.current !== null) {
      window.clearTimeout(suppressTimerRef.current)
    }
    suppressTimerRef.current = window.setTimeout(() => {
      suppressClickRef.current = false
      suppressTimerRef.current = null
    }, 0)
  }, [])

  const handleDragStart = (event: DragStartEvent) => {
    if (suppressTimerRef.current !== null) {
      window.clearTimeout(suppressTimerRef.current)
      suppressTimerRef.current = null
    }
    suppressClickRef.current = true

    const id = String(event.active.id)
    const activeItem = items.find((i) => i.id === id)
    if (!activeItem) return

    const originColItems = items.filter((i) => i.stage === activeItem.stage).sort(sortStageItems)
    const originIndex = originColItems.findIndex((i) => i.id === id)

    dragOriginRef.current = {
      stage: activeItem.stage,
      index: originIndex === -1 ? 0 : originIndex,
    }
    setActiveId(id)
    setActiveOverStage(activeItem.stage)
    setDraftItems(items)
  }

  const handleDragOver = (event: DragOverEvent) => {
    const { active, over } = event
    if (!over) {
      setActiveOverStage(null)
      return
    }

    const activeItemId = String(active.id)
    const overId = String(over.id)
    if (activeItemId === overId) return

    const currentItems = draftItems ?? items
    const activeContainer = getContainerStage(currentItems, activeItemId)
    const overContainer = getContainerStage(currentItems, overId)

    if (!activeContainer || !overContainer) return

    setActiveOverStage(overContainer)

    if (activeContainer === overContainer) return

    const translated = active.rect.current.translated
    const isBelowOverItem = Boolean(
      translated && translated.top + translated.height / 2 > over.rect.top + over.rect.height / 2,
    )

    setDraftItems((prev) =>
      previewCrossColumnMove(prev ?? items, activeItemId, overId, isBelowOverItem),
    )
  }

  const handleDragEnd = (event: DragEndEvent) => {
    const { active, over } = event
    const workingItems = draftItems ?? items
    const origin = dragOriginRef.current
    clearDragState()

    if (!over) return

    const move = resolveDropMove(workingItems, String(active.id), String(over.id), origin)
    if (move) {
      onMoveItem(move.itemId, move.stage, move.position)
    }
  }

  const handleDragCancel = () => {
    clearDragState()
  }

  const handleSelect = useCallback(
    (item: PrintItem) => {
      if (suppressClickRef.current) return
      onSelect(item)
    },
    [onSelect],
  )

  const workingItems = draftItems ?? items
  const activeItem = activeId ? (workingItems.find((i) => i.id === activeId) ?? null) : null

  return (
    <DndContext
      sensors={sensors}
      collisionDetection={collisionDetection}
      onDragStart={handleDragStart}
      onDragOver={handleDragOver}
      onDragEnd={handleDragEnd}
      onDragCancel={handleDragCancel}
    >
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-4">
        {STAGES.map((stage) => {
          const colItems = workingItems.filter((i) => i.stage === stage.id).sort(sortStageItems)
          return (
            <StageColumn
              key={stage.id}
              stage={stage.id}
              label={stage.label}
              accent={stage.accent}
              items={colItems}
              isDropTarget={activeOverStage === stage.id}
              onSelect={handleSelect}
            />
          )
        })}
      </div>

      <DragOverlay dropAnimation={DROP_ANIMATION}>
        {activeItem ? <PrintCardContent item={activeItem} isOverlay /> : null}
      </DragOverlay>
    </DndContext>
  )
}
