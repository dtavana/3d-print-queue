import type { StudioLinkResponse } from './types'

export interface NavigatorLike {
  platform?: string
  userAgent?: string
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

/**
 * Detects desktop macOS environments while excluding iOS/iPadOS user agents.
 */
export function isMacOS(
  nav: NavigatorLike | undefined = typeof navigator !== 'undefined'
    ? (navigator as NavigatorLike)
    : undefined,
): boolean {
  if (!nav) return false

  const uaDataPlatform = nav.userAgentData?.platform?.trim()
  if (uaDataPlatform) {
    return /^mac/i.test(uaDataPlatform)
  }

  const platform = nav.platform?.trim()
  if (platform) {
    return /^mac/i.test(platform)
  }

  const ua = nav.userAgent ?? ''
  if (/iphone|ipad|ipod/i.test(ua)) {
    return false
  }
  return /macintosh|mac os x/i.test(ua)
}

/**
 * Selects the OS-appropriate Bambu Studio URI scheme, falling back gracefully
 * to `studio_url` when `studio_url_macos` is absent.
 */
export function selectStudioLink(
  link: StudioLinkResponse,
  mac: boolean = isMacOS(),
): StudioLinkTarget {
  if (mac && link.studio_url_macos) {
    return {
      url: link.studio_url_macos,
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
