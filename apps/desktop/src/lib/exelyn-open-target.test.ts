import { describe, expect, it } from 'vitest'

import {
  normalizeExelynOpenString,
  pathFromExelynDeepLink,
  pathFromOpenDeepLink,
  resolveExelynOpenPath
} from './exelyn-open-target'

describe('normalizeExelynOpenString', () => {
  it('accepts hash-router paths and strips a leading hash', () => {
    expect(normalizeExelynOpenString('/index-network/intent/1')).toBe('/index-network/intent/1')
    expect(normalizeExelynOpenString('#/index-network/intent/1')).toBe('/index-network/intent/1')
  })

  it('maps plugin-scoped exelyn:// deep links to the same path', () => {
    expect(normalizeExelynOpenString('exelyn://index-network/intent/1')).toBe('/index-network/intent/1')
    expect(normalizeExelynOpenString('exelyn://index-network/intent/1?focus=true')).toBe(
      '/index-network/intent/1?focus=true'
    )
  })

  it('maps exelyn://open/… deep links by stripping the open host', () => {
    expect(normalizeExelynOpenString('exelyn://open/index-network/intent/1')).toBe('/index-network/intent/1')
    expect(normalizeExelynOpenString('exelyn://open/settings/plugins')).toBe('/settings/plugins')
  })

  it('rejects reserved exelyn kinds and unsafe paths', () => {
    expect(normalizeExelynOpenString('exelyn://blueprint/morning-brief')).toBeNull()
    expect(normalizeExelynOpenString('exelyn://plugin/install')).toBeNull()
    expect(normalizeExelynOpenString('https://example.com/x')).toBeNull()
    expect(normalizeExelynOpenString('/../etc/passwd')).toBeNull()
    expect(normalizeExelynOpenString('index-network')).toBeNull()
  })
})

describe('resolveExelynOpenPath', () => {
  it('merges structured path + params', () => {
    expect(resolveExelynOpenPath({ path: '/index-network/intent/1', params: { focus: 'true' } })).toBe(
      '/index-network/intent/1?focus=true'
    )
  })

  it('resolves href the same as a bare string', () => {
    expect(resolveExelynOpenPath({ href: 'exelyn://index-network/intent/1' })).toBe('/index-network/intent/1')
  })
})

describe('pathFromExelynDeepLink', () => {
  it('builds the navigate path from a plugin-scoped deep-link payload', () => {
    expect(pathFromExelynDeepLink('index-network', 'intent/1')).toBe('/index-network/intent/1')
  })

  it('builds the navigate path from exelyn://open/… payloads', () => {
    expect(pathFromOpenDeepLink('index-network/intent/1')).toBe('/index-network/intent/1')
    expect(pathFromExelynDeepLink('open', 'agent/42')).toBe('/agent/42')
  })

  it('ignores reserved kinds', () => {
    expect(pathFromExelynDeepLink('blueprint', 'morning-brief')).toBeNull()
    expect(pathFromExelynDeepLink('plugin', 'install')).toBeNull()
  })
})
