import { describe, expect, it } from 'vitest'

import {
  normalizeEXELYNOpenString,
  pathFromEXELYNDeepLink,
  pathFromOpenDeepLink,
  resolveEXELYNOpenPath
} from './exelyn-open-target'

describe('normalizeEXELYNOpenString', () => {
  it('accepts hash-router paths and strips a leading hash', () => {
    expect(normalizeEXELYNOpenString('/index-network/intent/1')).toBe('/index-network/intent/1')
    expect(normalizeEXELYNOpenString('#/index-network/intent/1')).toBe('/index-network/intent/1')
  })

  it('maps plugin-scoped exelyn:// deep links to the same path', () => {
    expect(normalizeEXELYNOpenString('exelyn://index-network/intent/1')).toBe('/index-network/intent/1')
    expect(normalizeEXELYNOpenString('exelyn://index-network/intent/1?focus=true')).toBe(
      '/index-network/intent/1?focus=true'
    )
  })

  it('maps exelyn://open/… deep links by stripping the open host', () => {
    expect(normalizeEXELYNOpenString('exelyn://open/index-network/intent/1')).toBe('/index-network/intent/1')
    expect(normalizeEXELYNOpenString('exelyn://open/settings/plugins')).toBe('/settings/plugins')
  })

  it('rejects reserved exelyn kinds and unsafe paths', () => {
    expect(normalizeEXELYNOpenString('exelyn://blueprint/morning-brief')).toBeNull()
    expect(normalizeEXELYNOpenString('exelyn://plugin/install')).toBeNull()
    expect(normalizeEXELYNOpenString('https://example.com/x')).toBeNull()
    expect(normalizeEXELYNOpenString('/../etc/passwd')).toBeNull()
    expect(normalizeEXELYNOpenString('index-network')).toBeNull()
  })
})

describe('resolveEXELYNOpenPath', () => {
  it('merges structured path + params', () => {
    expect(resolveEXELYNOpenPath({ path: '/index-network/intent/1', params: { focus: 'true' } })).toBe(
      '/index-network/intent/1?focus=true'
    )
  })

  it('resolves href the same as a bare string', () => {
    expect(resolveEXELYNOpenPath({ href: 'exelyn://index-network/intent/1' })).toBe('/index-network/intent/1')
  })
})

describe('pathFromEXELYNDeepLink', () => {
  it('builds the navigate path from a plugin-scoped deep-link payload', () => {
    expect(pathFromEXELYNDeepLink('index-network', 'intent/1')).toBe('/index-network/intent/1')
  })

  it('builds the navigate path from exelyn://open/… payloads', () => {
    expect(pathFromOpenDeepLink('index-network/intent/1')).toBe('/index-network/intent/1')
    expect(pathFromEXELYNDeepLink('open', 'agent/42')).toBe('/agent/42')
  })

  it('ignores reserved kinds', () => {
    expect(pathFromEXELYNDeepLink('blueprint', 'morning-brief')).toBeNull()
    expect(pathFromEXELYNDeepLink('plugin', 'install')).toBeNull()
  })
})
