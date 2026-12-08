// @vitest-environment jsdom
import { afterEach, describe, expect, it, type Mock, vi } from 'vitest'

import { exelynApi, setApiRequestConnection } from './client'

describe('exelynApi in-flight GET coalescing', () => {
  const originalDesktop = window.exelynDesktop

  afterEach(() => {
    setApiRequestConnection(null)
    Object.defineProperty(window, 'exelynDesktop', { configurable: true, value: originalDesktop, writable: true })
  })

  function installMockApi(api: Mock) {
    Object.defineProperty(window, 'exelynDesktop', {
      configurable: true,
      value: { api },
      writable: true
    })
  }

  it('coalesces concurrent identical GET requests and issues a fresh call after settlement', async () => {
    const first = Promise.withResolvers<{ ok: boolean }>()
    const second = Promise.withResolvers<{ ok: boolean }>()
    const api = vi.fn().mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
    installMockApi(api)

    const a = exelynApi<{ ok: boolean }>({ path: '/api/profiles' })
    const b = exelynApi<{ ok: boolean }>({ path: '/api/profiles' })

    expect(api).toHaveBeenCalledTimes(1)
    first.resolve({ ok: true })
    expect(await Promise.all([a, b])).toEqual([{ ok: true }, { ok: true }])

    const c = exelynApi<{ ok: boolean }>({ path: '/api/profiles' })
    expect(api).toHaveBeenCalledTimes(2)
    second.resolve({ ok: false })
    expect(await c).toEqual({ ok: false })
  })

  it('never coalesces mutations or distinct profile/connection scopes', async () => {
    const api = vi.fn(() => Promise.withResolvers<unknown>().promise)
    installMockApi(api)

    void exelynApi({ path: '/api/config', profile: 'default' })
    void exelynApi({ path: '/api/config', profile: 'ops' })
    void exelynApi({ connectionId: 'remote-1', path: '/api/config', profile: 'default' })
    void exelynApi({ body: { a: 1 }, method: 'POST', path: '/api/config' })
    void exelynApi({ body: { a: 1 }, method: 'POST', path: '/api/config' })

    expect(api).toHaveBeenCalledTimes(5)
  })
})
