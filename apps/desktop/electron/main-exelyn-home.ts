// The Exelyn home the desktop main process runs against, resolved once at boot.
// Resolving it here also registers it with the file-preview read guard, so the
// home's (and every profile's) credential stores are refused before any IPC
// read can be served.

import { resolveDesktopExelynHome } from './data-paths'
import { directoryExists } from './fs-probes'
import { setSensitiveExelynHome } from './hardening'
import { readWindowsUserEnvVar } from './windows-user-env'

export function resolveMainExelynHome(home: string): string {
  const exelynHome = resolveDesktopExelynHome({
    home,
    directoryExists,
    readWindowsHome: (): string | null => readWindowsUserEnvVar('EXELYN_HOME')
  })

  setSensitiveExelynHome(exelynHome)

  return exelynHome
}
