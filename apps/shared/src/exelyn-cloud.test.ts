import { describe, expect, it } from 'vitest'

import { isExelynCloudUrl } from './exelyn-cloud'

describe('isExelynCloudUrl', () => {
  it('recognises production and staging agent hosts, nothing else', () => {
    expect(isExelynCloudUrl('https://ares-3009.agents.exelyn.ai')).toBe(true)
    expect(isExelynCloudUrl('https://ares--app.agents.staging-exelyn.ai/')).toBe(true)
    expect(isExelynCloudUrl('https://agents.exelyn.ai.evil.example')).toBe(false)
    expect(isExelynCloudUrl('https://my-box.tailnet.ts.net')).toBe(false)
    expect(isExelynCloudUrl('not a url')).toBe(false)
    expect(isExelynCloudUrl(undefined)).toBe(false)
  })
})
