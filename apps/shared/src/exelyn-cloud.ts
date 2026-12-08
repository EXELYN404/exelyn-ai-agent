/**
 * Exelyn Cloud agents: their public host is `<label>.agents.exelyn.ai`
 * (staging `<label>.agents.staging-exelyn.ai`), the URL the portal gives
 * each agent. Cloud updates an agent by replacing its image, so nothing may run
 * `exelyn update` against one.
 */

const EXELYN_CLOUD_HOST_SUFFIXES = ['.agents.exelyn.ai', '.agents.staging-exelyn.ai']

/** Why an update target is skipped: the platform updates it. */
export const EXELYN_CLOUD_MANAGED = 'cloud-managed'

export function isExelynCloudUrl(url: null | string | undefined): boolean {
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
