// @vitest-environment jsdom
import { act, renderHook } from '@testing-library/react'
import { createRef } from 'react'
import { afterEach, expect, it, vi } from 'vitest'

import type * as EXELYNApi from '@/exelyn'
import { $confirmRequest, settleConfirm } from '@/store/confirm'
import { $settingsScopeOverride } from '@/store/settings-scope'

const getEXELYNConfigRecord = vi.fn(async (..._args: unknown[]) => ({ model: { default: 'gpt-5' } }))
const getEXELYNConfigDefaults = vi.fn(async (..._args: unknown[]) => ({ model: { default: '' } }))
const saveEXELYNConfig = vi.fn(async (..._args: unknown[]) => ({ ok: true }))

vi.mock('@/exelyn', async importOriginal => ({
  ...(await importOriginal<typeof EXELYNApi>()),
  getEXELYNConfigDefaults: (...args: unknown[]) => getEXELYNConfigDefaults(...args),
  getEXELYNConfigRecord: (...args: unknown[]) => getEXELYNConfigRecord(...args),
  saveEXELYNConfig: (...args: unknown[]) => saveEXELYNConfig(...args)
}))

import { useConfigTransfer } from './config-transfer'

afterEach(() => {
  $settingsScopeOverride.set(null)
  settleConfirm(false)
  vi.clearAllMocks()
})

// HADESK-57: export and reset are rows on the same page as the "Applies to" selector, so they act on
// the profile it names, like every field above them, and the reset confirm says which one.
it('exports and resets the Applies-to profile, not the active one', async () => {
  $settingsScopeOverride.set('worker')
  URL.createObjectURL = vi.fn(() => 'blob:config')
  URL.revokeObjectURL = vi.fn()
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined)
  const { result } = renderHook(() => useConfigTransfer(createRef<HTMLInputElement>()))

  await act(() => result.current.exportConfig())
  expect(getEXELYNConfigRecord).toHaveBeenCalledExactlyOnceWith('worker')

  let reset: Promise<void> | undefined
  act(() => {
    reset = result.current.resetConfig()
  })
  await vi.waitFor(() => expect($confirmRequest.get()).not.toBeNull())
  expect($confirmRequest.get()?.details).toEqual([{ label: 'Applies to', value: 'worker' }])
  expect(saveEXELYNConfig).not.toHaveBeenCalled()
  await act(async () => {
    settleConfirm(true)
    await reset
  })
  expect(getEXELYNConfigDefaults).toHaveBeenCalledExactlyOnceWith('worker')
  expect(saveEXELYNConfig).toHaveBeenCalledExactlyOnceWith({ model: { default: '' } }, 'worker')
})
