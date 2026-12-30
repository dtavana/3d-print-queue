import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import type { PrintItem, StudioLinkResponse } from '@/lib/types'
import { ItemDetailSheet } from './ItemDetailSheet'

vi.mock('@/lib/api', () => ({
  api: {
    createStudioLink: vi.fn(),
    updateItem: vi.fn(),
    updatePlate: vi.fn(),
    uploadFile: vi.fn(),
    deleteItem: vi.fn(),
    archiveItem: vi.fn(),
    unarchiveItem: vi.fn(),
    reprintItem: vi.fn(),
  },
}))

function makeItem(id: string, title: string): PrintItem {
  return {
    id,
    title,
    notes: '',
    stage: 'ready',
    position: 0,
    priority: 'normal',
    source_url: null,
    source_site: null,
    thumbnail_url: null,
    quantity_target: 1,
    quantity_printed: 0,
    printer_id: null,
    estimated_print_seconds: null,
    tags: [],
    external_session_id: null,
    external_session_provider: null,
    created_at: '2026-12-01T00:00:00Z',
    updated_at: '2026-12-01T00:00:00Z',
    completed_at: null,
    files: [
      {
        id: `file-${id}`,
        item_id: id,
        original_filename: 'bracket.3mf',
        file_type: '3mf',
        file_size_bytes: 1024,
        is_sliced: true,
        parsed_metadata: null,
        download_url: `/api/files/file-${id}/download`,
        created_at: '2026-12-01T00:00:00Z',
      },
    ],
    plates: [],
    filaments: [],
    ams_match: { status: 'unspecified', matched_slots: [] },
  }
}

const SAMPLE_LINK: StudioLinkResponse = {
  studio_url:
    'bambustudio://open?file=https%3A%2F%2Fprints.example.com%2Fapi%2Fpublic%2Ffiles%2Ffile-1%2Fbracket.3mf%3Fexp%3D1%26sig%3Dabc&name=bracket.3mf',
  studio_url_mac:
    'bambustudioopen://https%3A%2F%2Fprints.example.com%2Fapi%2Fpublic%2Ffiles%2Ffile-1%2Fbracket.3mf%3Fexp%3D1%26sig%3Dabc&name=bracket.3mf',
  download_url: '/api/files/file-1/download',
  filename: 'bracket.3mf',
  expires_at: 1700000900,
}

describe('ItemDetailSheet', () => {
  const originalLocation = window.location
  let assignedHref = 'https://prints.example.com/'

  beforeEach(() => {
    assignedHref = 'https://prints.example.com/'
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: {
        get href() {
          return assignedHref
        },
        set href(val: string) {
          assignedHref = val
        },
      },
    })
  })

  afterEach(() => {
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: originalLocation,
    })
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
  })

  it('launches bambustudioopen:// on macOS and shows scheme + HTTP 401 troubleshooting hints', async () => {
    vi.stubGlobal('navigator', {
      platform: 'MacIntel',
      userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)',
    })
    vi.mocked(api.createStudioLink).mockResolvedValueOnce(SAMPLE_LINK)

    render(
      <ItemDetailSheet
        item={makeItem('item-1', 'Mac Bracket')}
        open={true}
        onOpenChange={vi.fn()}
        onUpdated={vi.fn()}
        onDeleted={vi.fn()}
      />,
    )

    fireEvent.click(screen.getByRole('button', { name: /Open in Bambu Studio/i }))

    await waitFor(() => {
      expect(assignedHref).toBe(SAMPLE_LINK.studio_url_mac)
    })

    const status = screen.getByRole('status')
    expect(status.textContent).toContain('Sent to Bambu Studio via bambustudioopen:// (macOS).')
    expect(status.textContent).toContain('Nothing opened or download failed?')
    expect(status.textContent).toContain('HTTP 401')
    expect(status.textContent).toContain('/api/public/files/*/*')
  })

  it('launches bambustudio:// on Windows/Linux', async () => {
    vi.stubGlobal('navigator', {
      platform: 'Win32',
      userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)',
    })
    vi.mocked(api.createStudioLink).mockResolvedValueOnce(SAMPLE_LINK)

    render(
      <ItemDetailSheet
        item={makeItem('item-1', 'Win Bracket')}
        open={true}
        onOpenChange={vi.fn()}
        onUpdated={vi.fn()}
        onDeleted={vi.fn()}
      />,
    )

    fireEvent.click(screen.getByRole('button', { name: /Open in Bambu Studio/i }))

    await waitFor(() => {
      expect(assignedHref).toBe(SAMPLE_LINK.studio_url)
    })

    const status = screen.getByRole('status')
    expect(status.textContent).toContain('Sent to Bambu Studio via bambustudio://.')
    expect(status.textContent).not.toContain('(macOS)')
  })

  it('clears previous studioLaunch banner when switching items or closing', async () => {
    vi.stubGlobal('navigator', {
      platform: 'MacIntel',
      userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)',
    })
    vi.mocked(api.createStudioLink).mockResolvedValueOnce(SAMPLE_LINK)

    const { rerender } = render(
      <ItemDetailSheet
        item={makeItem('item-1', 'First Bracket')}
        open={true}
        onOpenChange={vi.fn()}
        onUpdated={vi.fn()}
        onDeleted={vi.fn()}
      />,
    )

    fireEvent.click(screen.getByRole('button', { name: /Open in Bambu Studio/i }))
    await waitFor(() => {
      expect(screen.getByRole('status')).toBeTruthy()
    })

    rerender(
      <ItemDetailSheet
        item={makeItem('item-2', 'Second Bracket')}
        open={true}
        onOpenChange={vi.fn()}
        onUpdated={vi.fn()}
        onDeleted={vi.fn()}
      />,
    )

    expect(screen.queryByRole('status')).toBeNull()

    vi.mocked(api.createStudioLink).mockResolvedValueOnce(SAMPLE_LINK)
    fireEvent.click(screen.getByRole('button', { name: /Open in Bambu Studio/i }))
    await waitFor(() => {
      expect(screen.getByRole('status')).toBeTruthy()
    })

    rerender(
      <ItemDetailSheet
        item={makeItem('item-2', 'Second Bracket')}
        open={false}
        onOpenChange={vi.fn()}
        onUpdated={vi.fn()}
        onDeleted={vi.fn()}
      />,
    )
    rerender(
      <ItemDetailSheet
        item={makeItem('item-2', 'Second Bracket')}
        open={true}
        onOpenChange={vi.fn()}
        onUpdated={vi.fn()}
        onDeleted={vi.fn()}
      />,
    )

    expect(screen.queryByRole('status')).toBeNull()
  })

  it('shows error banner without launch banner when createStudioLink fails', async () => {
    vi.mocked(api.createStudioLink).mockRejectedValueOnce(new Error('Network offline'))

    render(
      <ItemDetailSheet
        item={makeItem('item-1', 'Error Bracket')}
        open={true}
        onOpenChange={vi.fn()}
        onUpdated={vi.fn()}
        onDeleted={vi.fn()}
      />,
    )

    fireEvent.click(screen.getByRole('button', { name: /Open in Bambu Studio/i }))

    await waitFor(() => {
      expect(screen.getByText('Network offline')).toBeTruthy()
    })
    expect(screen.queryByRole('status')).toBeNull()
  })

  it('shows Archive button only for active done items and invokes archiveItem', async () => {
    const doneItem = { ...makeItem('item-done', 'Done Part'), stage: 'done' as const }
    const archivedResult = { ...doneItem, archived_at: '2026-12-29T00:00:00Z' }
    vi.mocked(api.archiveItem).mockResolvedValueOnce(archivedResult)
    const onUpdated = vi.fn()

    const { rerender } = render(
      <ItemDetailSheet
        item={makeItem('item-ready', 'Ready Part')}
        open={true}
        onOpenChange={vi.fn()}
        onUpdated={onUpdated}
        onDeleted={vi.fn()}
      />,
    )
    expect(screen.queryByRole('button', { name: 'Archive' })).toBeNull()

    rerender(
      <ItemDetailSheet
        item={doneItem}
        open={true}
        onOpenChange={vi.fn()}
        onUpdated={onUpdated}
        onDeleted={vi.fn()}
      />,
    )
    const archiveBtn = screen.getByRole('button', { name: 'Archive' })
    fireEvent.click(archiveBtn)

    await waitFor(() => {
      expect(api.archiveItem).toHaveBeenCalledWith('item-done')
      expect(onUpdated).toHaveBeenCalledWith(archivedResult)
    })
  })

  it('renders archived and pruned-blob states cleanly and controls Studio button by source_url', async () => {
    const baseItem = makeItem('item-pruned', 'Pruned Part')
    const prunedArchivedNoUrl: PrintItem = {
      ...baseItem,
      stage: 'done',
      thumbnail_url: '/api/thumbnails/pruned.png',
      archived_at: '2026-11-01T00:00:00Z',
      blobs_pruned_at: '2026-12-01T00:00:00Z',
      files: [
        {
          ...baseItem.files[0],
          pruned_at: '2026-12-01T00:00:00Z',
        },
      ],
    }

    const unarchivedItem = { ...prunedArchivedNoUrl, archived_at: null }
    const reprintedItem = {
      ...prunedArchivedNoUrl,
      stage: 'ready' as const,
      quantity_printed: 0,
      completed_at: null,
      archived_at: null,
    }
    vi.mocked(api.unarchiveItem).mockResolvedValueOnce(unarchivedItem)
    vi.mocked(api.reprintItem).mockResolvedValueOnce(reprintedItem)
    const onUpdated = vi.fn()

    const { rerender } = render(
      <ItemDetailSheet
        item={prunedArchivedNoUrl}
        open={true}
        onOpenChange={vi.fn()}
        onUpdated={onUpdated}
        onDeleted={vi.fn()}
      />,
    )

    expect(screen.getByText('Archived')).toBeTruthy()
    expect(screen.getByText('Files pruned')).toBeTruthy()
    expect(screen.getByText('Pruned')).toBeTruthy()
    expect(screen.queryByRole('link', { name: /Download/i })).toBeNull()
    expect(document.querySelector('img[src="/api/thumbnails/pruned.png"]')).toBeNull()
    expect(
      (screen.getByRole('button', { name: /Open in Bambu Studio/i }) as HTMLButtonElement).disabled,
    ).toBe(true)

    fireEvent.click(screen.getByRole('button', { name: 'Unarchive' }))
    await waitFor(() => expect(onUpdated).toHaveBeenCalledWith(unarchivedItem))

    fireEvent.click(screen.getByRole('button', { name: 'Reprint' }))
    await waitFor(() => expect(onUpdated).toHaveBeenCalledWith(reprintedItem))

    // When source_url exists, Open in Bambu Studio remains enabled even when .3mf is pruned
    rerender(
      <ItemDetailSheet
        item={{
          ...prunedArchivedNoUrl,
          source_url: 'https://makerworld.com/en/models/42',
        }}
        open={true}
        onOpenChange={vi.fn()}
        onUpdated={onUpdated}
        onDeleted={vi.fn()}
      />,
    )
    expect(
      (screen.getByRole('button', { name: /Open in Bambu Studio/i }) as HTMLButtonElement).disabled,
    ).toBe(false)
  })
})
