import type { StudioLinkResponse } from './types'

type PlatformNavigator = Pick<Navigator, 'userAgent' | 'platform'>

export function isMacPlatform(nav?: PlatformNavigator): boolean {
  const target = nav ?? (typeof navigator !== 'undefined' ? navigator : undefined)
  if (!target) return false
  const ua = target.userAgent ?? ''
  if (/iPhone|iPad|iPod/i.test(ua)) return false
  const platform = target.platform ?? ''
  return /Mac/i.test(platform) || /Macintosh|Mac OS X/i.test(ua)
}

export function selectStudioUrl(
  link: Pick<StudioLinkResponse, 'studio_url' | 'studio_url_mac'>,
  nav?: PlatformNavigator,
): string {
  if (isMacPlatform(nav) && link.studio_url_mac) {
    return link.studio_url_mac
  }
  return link.studio_url
}
