import { vi } from 'vitest'

import type { ExelynApiRequest } from '@/global'

/** Install a fake `window.exelynDesktop.api`, the preload bridge every REST helper sends through. */
export function installRestBridge(answer: (request: ExelynApiRequest) => object) {
  const api = vi.fn(async (request: ExelynApiRequest) => answer(request))

  Object.defineProperty(window, 'exelynDesktop', { configurable: true, value: { api }, writable: true })

  return api
}
