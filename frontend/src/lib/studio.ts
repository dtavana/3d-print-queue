import type { StudioLinkResponse } from './types'

export type PlatformNavigator = Pick<Navigator, 'userAgent' | 'platform'> & {
  userAgentData?: {
    platform?: string
  }
}

export type StudioScheme = 'bambustudioopen://' | 'bambustudio://'

export interface StudioLinkTarget {
  url: string
  scheme: StudioScheme
  isMac: boolean
}

export function isMacPlatform(nav?: PlatformNavigator): boolean {
  const target =
    nav ?? (typeof navigator !== 'undefined' ? (navigator as PlatformNavigator) : undefined)
  if (!target) return false

  const uaDataPlatform = target.userAgentData?.platform?.trim()
  if (uaDataPlatform) {
    return /^mac/i.test(uaDataPlatform)
  }

  const ua = target.userAgent ?? ''
  if (/iPhone|iPad|iPod/i.test(ua)) return false
  const platform = target.platform ?? ''
  return /Mac/i.test(platform) || /Macintosh|Mac OS X/i.test(ua)
}

export function selectStudioLink(
  link: Pick<StudioLinkResponse, 'studio_url' | 'studio_url_mac'>,
  nav?: PlatformNavigator,
): StudioLinkTarget {
  const mac = isMacPlatform(nav)
  if (mac && link.studio_url_mac) {
    return {
      url: link.studio_url_mac,
      scheme: 'bambustudioopen://',
      isMac: true,
    }
  }
  return {
    url: link.studio_url,
    scheme: 'bambustudio://',
    isMac: mac,
  }
}

export function selectStudioUrl(
  link: Pick<StudioLinkResponse, 'studio_url' | 'studio_url_mac'>,
  nav?: PlatformNavigator,
): string {
  return selectStudioLink(link, nav).url
}
