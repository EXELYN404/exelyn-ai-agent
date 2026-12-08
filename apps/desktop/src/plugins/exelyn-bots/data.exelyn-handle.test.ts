/**
 * @exelyn belongs to the default bot only while its source has no real
 * (pre-reservation) `exelyn` profile. With one, the roster shows exactly one
 * @exelyn — the real profile — and the default answers to @default, so a
 * typed @exelyn reaches the same profile the backend's message_agent does.
 */

import { describe, expect, it, vi } from 'vitest'

import { botHandle, botMentionTag, claimDefaultHandles, mergeMultiSourceRoster, resolveRosterMentions } from './data'
import { previewKind } from './row-helpers'
import type { RosterRow } from './types'

vi.mock('@exelyn/plugin-sdk', async () => {
  const { atom } = await import('nanostores')

  return { atom, host: {}, queryClient: undefined, useQuery: vi.fn(), useValue: vi.fn() }
})

vi.mock('./shared', () => ({ getPluginCtx: () => null, ID: 'exelyn-bots' }))

function roster(names: string[]): RosterRow[] {
  const local = { profiles: names.map(name => ({ name })) }

  // What Electron's buildAgentRoster reports for a single local source: bare-name handles.
  const union = {
    agents: names.map(profile => ({
      connectionId: 'local',
      connectionKind: 'local' as const,
      connectionLabel: 'This device',
      handle: profile,
      profile,
      targetProfile: profile
    })),
    primaryConnectionId: 'local'
  }

  return mergeMultiSourceRoster(local, union, 'local').profiles as RosterRow[]
}

describe('the @exelyn handle', () => {
  it.each([
    [['default', 'researcher'], 'default'],
    [['default', 'exelyn', 'researcher'], 'exelyn']
  ])('roster %j shows one @exelyn and a typed @exelyn reaches %s', (names, owner) => {
    const rows = roster(names)
    const handles = rows.map(row => botHandle(row.name, row))

    expect(handles.filter(handle => handle === 'exelyn')).toHaveLength(1)
    expect(rows.map(row => botMentionTag(row)).filter(tag => tag === 'exelyn')).toHaveLength(1)
    expect(resolveRosterMentions('@exelyn ping', rows, { name: 'researcher' }).map(row => row.name)).toEqual([owner])
  })

  it('names the default @default once a real exelyn profile holds the handle', () => {
    const rows = roster(['default', 'exelyn', 'researcher'])
    const byName = Object.fromEntries(rows.map(row => [row.name, botHandle(row.name, row)]))

    expect(byName).toEqual({ default: 'default', exelyn: 'exelyn', researcher: 'researcher' })
    expect(resolveRosterMentions('@default ping', rows, { name: 'researcher' }).map(row => row.name)).toEqual(['default'])
  })

  it('keeps each source separate: a remote exelyn profile does not rename the local default', () => {
    const rows = claimDefaultHandles<Partial<RosterRow>>([
      { connectionId: 'local', name: 'default' },
      { connectionId: 'mini', name: 'default' },
      { connectionId: 'mini', name: 'exelyn' }
    ])

    expect(rows.map(row => botHandle(String(row.name), row))).toEqual(['exelyn', 'default', 'exelyn'])
  })

  it("never lets a source's stale 'exelyn' handle on its default answer @exelyn", () => {
    // An older backend labels its default @exelyn even beside a real exelyn profile.
    const rows = claimDefaultHandles<RosterRow>([
      { connectionId: 'mini', handle: 'exelyn', name: 'default', remoteSource: true },
      { connectionId: 'mini', handle: 'exelyn', name: 'exelyn', remoteSource: true },
      { connectionId: 'local', name: 'researcher' }
    ])

    expect(resolveRosterMentions('@exelyn ping', rows, { name: 'researcher' }).map(row => row.name)).toEqual(['exelyn'])
  })

  it('names a DM sender in a row preview by its roster handle', () => {
    const rows = claimDefaultHandles<RosterRow>(
      ['default', 'exelyn', 'researcher'].map(name => ({ connectionId: 'local', name }))
    )

    const sender = (name: string, list: RosterRow[]) =>
      previewKind(`Message from 🤖 ${name} (@x): hi`, list, 'local').fromBot

    expect([sender('default', rows), sender('exelyn', rows)]).toEqual(['default', 'exelyn'])
    // No real exelyn profile: the default is still @exelyn (#89484).
    expect(sender('default', claimDefaultHandles<RosterRow>([{ connectionId: 'local', name: 'default' }]))).toBe(
      'exelyn'
    )
  })
})
