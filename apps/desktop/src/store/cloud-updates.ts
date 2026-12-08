/**
 * Exelyn Cloud owns updates for its agents: it replaces the agent's image, so
 * no in-app updater may be offered there. Two shapes reach a Cloud agent:
 *
 * - the Webapp served BY a Cloud agent (the tab's own origin is the agent):
 *   every update target is Cloud's, because the app itself comes from it;
 * - native Desktop CONNECTED to a Cloud agent: only the backend target is;
 *   the Desktop app on this machine still updates itself.
 */

import { isExelynCloudUrl } from '@exelyn/shared'
import { computed } from 'nanostores'

import type { ExelynConnection } from '@/global'
import { servedByExelynCloud } from '@/lib/exelyn-cloud-host'
import type { UpdateTarget } from '@/lib/update-copy'
import { $connection } from '@/store/session'

function connectedToExelynCloud(connection: ExelynConnection | null): boolean {
  return connection?.mode === 'remote' && (connection.remoteKind === 'cloud' || isExelynCloudUrl(connection.baseUrl))
}

/** Whether Exelyn Cloud owns updates for `target` under `connection`. */
export function cloudOwnsUpdates(target: UpdateTarget, connection: ExelynConnection | null = $connection.get()): boolean {
  return servedByExelynCloud() || (target === 'backend' && connectedToExelynCloud(connection))
}

/**
 * The target a generic "Update Exelyn" command acts on: the connected backend
 * in remote mode, unless Exelyn Cloud owns it — then this machine's own app.
 */
export function updateTargetFor(connection: ExelynConnection | null): UpdateTarget {
  return connection?.mode === 'remote' && !cloudOwnsUpdates('backend', connection) ? 'backend' : 'client'
}

/** Per target: true while every update control for it must stay hidden. */
export const $cloudOwnsUpdates = computed($connection, connection => ({
  backend: cloudOwnsUpdates('backend', connection),
  client: cloudOwnsUpdates('client', connection)
}))
