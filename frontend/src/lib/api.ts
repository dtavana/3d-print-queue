import { useEffect, useRef } from 'react'
import type {
  CreateItemInput,
  ItemStage,
  PrintItem,
  Printer,
  PrinterLiveState,
  ScrapedMetadata,
  ServerEvent,
  StudioLinkResponse,
} from './types'

async function apiFetch<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, {
    ...init,
    headers: {
      ...(init?.body instanceof FormData ? {} : { 'Content-Type': 'application/json' }),
      ...(init?.headers ?? {}),
    },
  })
  if (!res.ok) {
    let message = `Request failed (${res.status})`
    try {
      const data = await res.json()
      if (data?.error) message = data.error
    } catch {
      // ignore json parse failure
    }
    throw new Error(message)
  }
  if (res.status === 204) return undefined as T
  return res.json() as Promise<T>
}

export const api = {
  listItems: (params?: {
    archived?: 'exclude' | 'only' | 'include'
    q?: string
    limit?: number
    offset?: number
  }) => {
    const sp = new URLSearchParams()
    if (params?.archived) sp.set('archived', params.archived)
    if (params?.q !== undefined && params.q.trim() !== '') sp.set('q', params.q.trim())
    if (params?.limit !== undefined) sp.set('limit', String(params.limit))
    if (params?.offset !== undefined) sp.set('offset', String(params.offset))
    const qs = sp.toString()
    return apiFetch<PrintItem[]>(qs ? `/api/items?${qs}` : '/api/items')
  },
  getItem: (id: string) => apiFetch<PrintItem>(`/api/items/${id}`),
  archiveItem: (id: string) => apiFetch<PrintItem>(`/api/items/${id}/archive`, { method: 'POST' }),
  unarchiveItem: (id: string) =>
    apiFetch<PrintItem>(`/api/items/${id}/unarchive`, { method: 'POST' }),
  reprintItem: (id: string) => apiFetch<PrintItem>(`/api/items/${id}/reprint`, { method: 'POST' }),
  createItem: (input: CreateItemInput) =>
    apiFetch<PrintItem>('/api/items', { method: 'POST', body: JSON.stringify(input) }),
  updateItem: (id: string, patch: Record<string, unknown>) =>
    apiFetch<PrintItem>(`/api/items/${id}`, { method: 'PATCH', body: JSON.stringify(patch) }),
  deleteItem: (id: string) => apiFetch<void>(`/api/items/${id}`, { method: 'DELETE' }),
  reorderItem: (item_id: string, stage: ItemStage, position: number) =>
    apiFetch<{ ok: boolean }>('/api/items/reorder', {
      method: 'POST',
      body: JSON.stringify({ item_id, stage, position }),
    }),
  uploadFile: (itemId: string, file: File) => {
    const form = new FormData()
    form.append('file', file)
    return apiFetch<PrintItem>(`/api/items/${itemId}/files`, { method: 'POST', body: form })
  },
  updatePlate: (
    itemId: string,
    plateId: string,
    patch: {
      status?: 'pending' | 'printing' | 'done'
      quantity_target?: number
      quantity_printed?: number
    },
  ) =>
    apiFetch<PrintItem>(`/api/items/${itemId}/plates/${plateId}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    }),
  createStudioLink: (itemId: string) =>
    apiFetch<StudioLinkResponse>(`/api/items/${itemId}/studio-link`, { method: 'POST' }),
  scrapeUrl: (url: string) =>
    apiFetch<ScrapedMetadata>('/api/scrape-url', {
      method: 'POST',
      body: JSON.stringify({ url }),
    }),
  listPrinters: () => apiFetch<Printer[]>('/api/printers'),
  createPrinter: (input: {
    name: string
    model?: string
    serial: string
    lan_ip: string
    access_code: string
    enabled?: boolean
  }) => apiFetch<Printer>('/api/printers', { method: 'POST', body: JSON.stringify(input) }),
  updatePrinter: (
    id: string,
    input: Partial<{
      name: string
      model: string
      serial: string
      lan_ip: string
      access_code: string
      enabled: boolean
    }>,
  ) => apiFetch<Printer>(`/api/printers/${id}`, { method: 'PATCH', body: JSON.stringify(input) }),
  deletePrinter: (id: string) => apiFetch<void>(`/api/printers/${id}`, { method: 'DELETE' }),
  testPrinter: (id: string) =>
    apiFetch<{ ok: boolean; state?: PrinterLiveState; error?: string }>(
      `/api/printers/${id}/test`,
      { method: 'POST' },
    ),
}

export function useLiveEvents(handlers: {
  onSnapshot: (printers: PrinterLiveState[]) => void
  onPrinterState: (state: PrinterLiveState) => void
  onQueueUpdated: () => void
}) {
  const handlersRef = useRef(handlers)
  handlersRef.current = handlers

  useEffect(() => {
    const es = new EventSource('/api/events')

    const handleSnapshot = (e: MessageEvent) => {
      try {
        const data = JSON.parse(e.data) as ServerEvent
        if (data.type === 'snapshot') handlersRef.current.onSnapshot(data.printers)
      } catch {
        // ignore malformed event
      }
    }

    const handlePrinter = (e: MessageEvent) => {
      try {
        const data = JSON.parse(e.data) as ServerEvent
        if (data.type === 'printer_state') handlersRef.current.onPrinterState(data.state)
      } catch {
        // ignore malformed event
      }
    }

    const handleQueue = () => {
      handlersRef.current.onQueueUpdated()
    }

    es.addEventListener('snapshot', handleSnapshot)
    es.addEventListener('printer_state', handlePrinter)
    es.addEventListener('queue_updated', handleQueue)

    return () => {
      es.close()
    }
  }, [])
}
