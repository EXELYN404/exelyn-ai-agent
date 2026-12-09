/**
 * EXELYN Cloud agents: their public host is `<label>.agents.exelyn404.com`
 * (staging `<label>.agents.staging-exelyn404.com`), the URL the portal gives
 * each agent. Cloud updates an agent by replacing its image, so nothing may run
 * `exelyn update` against one.
 */

const EXELYN_CLOUD_HOST_SUFFIXES = ['.agents.exelyn404.com', '.agents.staging-exelyn404.com']

/** Why an update target is skipped: the platform updates it. */
export const EXELYN_CLOUD_MANAGED = 'cloud-managed'

export function isEXELYNCloudUrl(url: null | string | undefined): boolean {
  if (!url) {
    return false
  }

  try {
    const host = new URL(url).hostname.toLowerCase()

    return EXELYN_CLOUD_HOST_SUFFIXES.some(suffix => host.endsWith(suffix))
  } catch {
    return false
  }
}
