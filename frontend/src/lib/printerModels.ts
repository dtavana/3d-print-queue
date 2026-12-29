export interface PrinterModelInfo {
  id: string
  label: string
  lanIp: string
  accessCode: string
  serial: string
  note?: string
  wikiUrl: string
  serialWikiUrl: string
  lanWikiUrl: string
}

export const BAMBU_SERIAL_WIKI_URL = 'https://wiki.bambulab.com/en/general/find-sn'
export const BAMBU_LAN_WIKI_URL = 'https://wiki.bambulab.com/en/knowledge-sharing/enable-lan-mode'

export const PRINTER_MODELS: readonly PrinterModelInfo[] = [
  {
    id: 'P2S',
    label: 'P2S',
    lanIp: 'Settings → Network / Wi-Fi (also shown under Settings → LAN Only).',
    accessCode: 'Settings → LAN Only → Access Code (8 characters).',
    serial:
      'Settings → Device and Serial Number, Bambu Handy (Settings → Firmware Version), or rear QR sticker.',
    note: 'If Access Code appears blank, toggle Settings → LAN Only on to reveal it (you can turn LAN Only back off afterward to keep Bambu Cloud & Handy enabled).',
    wikiUrl: 'https://wiki.bambulab.com/en/p2s',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'P3C',
    label: 'P3C',
    lanIp: 'Settings → Network / Wi-Fi (also shown under Settings → LAN Only).',
    accessCode: 'Settings → LAN Only → Access Code (8 characters).',
    serial:
      'Settings → Device and Serial Number, Bambu Handy (Settings → Firmware Version), or rear QR sticker.',
    note: 'If Access Code appears blank, toggle Settings → LAN Only on to reveal it (you can turn LAN Only back off afterward to keep Bambu Cloud & Handy enabled).',
    wikiUrl: 'https://wiki.bambulab.com/en/home',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'P1S',
    label: 'P1S',
    lanIp: 'LCD menu → Settings → WLAN → IP.',
    accessCode: 'LCD menu → Settings → WLAN → Access Code (8 characters).',
    serial: 'LCD menu → Settings → Device → SN, Bambu Studio (Device → Update), or rear sticker.',
    wikiUrl: 'https://wiki.bambulab.com/en/p1',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'P1P',
    label: 'P1P',
    lanIp: 'LCD menu → Settings → WLAN → IP.',
    accessCode: 'LCD menu → Settings → WLAN → Access Code (8 characters).',
    serial: 'LCD menu → Settings → Device → SN, Bambu Studio (Device → Update), or rear sticker.',
    wikiUrl: 'https://wiki.bambulab.com/en/p1',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'X1C',
    label: 'X1C',
    lanIp: 'Settings (nut icon) → Network → IP.',
    accessCode: 'Settings → Network → Access Code (or Settings → LAN Only).',
    serial: 'Settings → Device → SN, Bambu Handy (Settings → Firmware Version), or rear sticker.',
    wikiUrl: 'https://wiki.bambulab.com/en/x1',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'X1E',
    label: 'X1E',
    lanIp: 'Settings (nut icon) → Network → IP (Wi-Fi or Ethernet).',
    accessCode: 'Settings → Network → Access Code (or Settings → LAN Only).',
    serial: 'Settings → Device → SN, Bambu Handy (Settings → Firmware Version), or rear sticker.',
    wikiUrl: 'https://wiki.bambulab.com/en/x1',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'X2D',
    label: 'X2D',
    lanIp: 'Settings → Network (also shown under Settings → LAN Only).',
    accessCode: 'Settings → LAN Only → Access Code (8 characters).',
    serial:
      'Settings → Device → SN, Bambu Handy (Settings → Firmware Version), or rear QR sticker.',
    note: 'If Access Code appears blank, toggle Settings → LAN Only on briefly to reveal it, then toggle it back off to keep Bambu Cloud & Handy enabled.',
    wikiUrl: 'https://wiki.bambulab.com/en/home',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'X3C',
    label: 'X3C',
    lanIp: 'Settings → Network (also shown under Settings → LAN Only).',
    accessCode: 'Settings → LAN Only → Access Code (8 characters).',
    serial:
      'Settings → Device → SN, Bambu Handy (Settings → Firmware Version), or rear QR sticker.',
    note: 'If Access Code appears blank, toggle Settings → LAN Only on briefly to reveal it, then toggle it back off to keep Bambu Cloud & Handy enabled.',
    wikiUrl: 'https://wiki.bambulab.com/en/home',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'H2D',
    label: 'H2D',
    lanIp: 'Settings → Network (also shown under Settings → LAN Only).',
    accessCode: 'Settings → LAN Only → Access Code (8 characters).',
    serial: 'Settings → Device → SN, Bambu Handy, or rear sticker.',
    wikiUrl: 'https://wiki.bambulab.com/en/h2d',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'H2S',
    label: 'H2S',
    lanIp: 'Settings → Network (also shown under Settings → LAN Only).',
    accessCode: 'Settings → LAN Only → Access Code (8 characters).',
    serial: 'Settings → Device → SN, Bambu Handy, or sticker inside the right panel corner.',
    wikiUrl: 'https://wiki.bambulab.com/en/h2s',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'H2C',
    label: 'H2C',
    lanIp: 'Settings → Network (also shown under Settings → LAN Only).',
    accessCode: 'Settings → LAN Only → Access Code (8 characters).',
    serial: 'Settings → Device → SN, Bambu Handy, or sticker inside the right panel corner.',
    wikiUrl: 'https://wiki.bambulab.com/en/h2c',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'H3C',
    label: 'H3C',
    lanIp: 'Settings → Network (also shown under Settings → LAN Only).',
    accessCode: 'Settings → LAN Only → Access Code (8 characters).',
    serial: 'Settings → Device → SN, Bambu Handy, or sticker inside the right panel corner.',
    wikiUrl: 'https://wiki.bambulab.com/en/home',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'A1',
    label: 'A1',
    lanIp: 'Settings → Wi-Fi or Settings → LAN Only Mode (page 3).',
    accessCode: 'Settings → LAN Only Mode (page 3) → Access Code.',
    serial: 'Settings → Device → SN, Bambu Handy, or rear sticker.',
    wikiUrl: 'https://wiki.bambulab.com/en/a1',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'A1 mini',
    label: 'A1 mini',
    lanIp: 'Settings → Wi-Fi or Settings → LAN Only Mode (page 3).',
    accessCode: 'Settings → LAN Only Mode (page 3) → Access Code.',
    serial: 'Settings → Device → SN, Bambu Handy, or rear sticker.',
    wikiUrl: 'https://wiki.bambulab.com/en/a1-mini',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'A2L',
    label: 'A2L',
    lanIp: 'Settings → Wi-Fi or Settings → LAN Only Mode.',
    accessCode: 'Settings → LAN Only Mode → Access Code (8 characters).',
    serial: 'Settings → Device → SN, Bambu Handy, or rear sticker.',
    wikiUrl: 'https://wiki.bambulab.com/en/home',
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
  {
    id: 'Other',
    label: 'Other',
    lanIp: 'Check the printer Network / Wi-Fi screen or your router DHCP leases.',
    accessCode: 'Check the printer Network or LAN Only menu for the 8-character code.',
    serial: 'Check Device Info on the touchscreen, physical label, or Bambu Handy / Studio.',
    wikiUrl: BAMBU_LAN_WIKI_URL,
    serialWikiUrl: BAMBU_SERIAL_WIKI_URL,
    lanWikiUrl: BAMBU_LAN_WIKI_URL,
  },
] as const

export function getPrinterModelInfo(model: string): PrinterModelInfo {
  return PRINTER_MODELS.find((m) => m.id === model) ?? PRINTER_MODELS[PRINTER_MODELS.length - 1]
}
