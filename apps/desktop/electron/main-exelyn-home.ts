// The EXELYN home the desktop main process runs against, resolved once at boot.
// Resolving it here also registers it with the file-preview read guard, so the
// home's (and every profile's) credential stores are refused before any IPC
// read can be served.

import { resolveDesktopEXELYNHome } from './data-paths'
import { directoryExists } from './fs-probes'
import { setSensitiveEXELYNHome } from './hardening'
import { readWindowsUserEnvVar } from './windows-user-env'

export function resolveMainEXELYNHome(home: string): string {
  const exelynHome = resolveDesktopEXELYNHome({
    home,
    directoryExists,
    readWindowsHome: (): string | null => readWindowsUserEnvVar('EXELYN_HOME')
  })

  setSensitiveEXELYNHome(exelynHome)

  return exelynHome
}
