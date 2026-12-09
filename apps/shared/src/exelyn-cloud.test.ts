import { describe, expect, it } from 'vitest'

import { isEXELYNCloudUrl } from './exelyn-cloud'

describe('isEXELYNCloudUrl', () => {
  it('recognises production and staging agent hosts, nothing else', () => {
    expect(isEXELYNCloudUrl('https://ares-3009.agents.nousresearch.com')).toBe(true)
    expect(isEXELYNCloudUrl('https://ares--app.agents.staging-nousresearch.com/')).toBe(true)
    expect(isEXELYNCloudUrl('https://agents.nousresearch.com.evil.example')).toBe(false)
    expect(isEXELYNCloudUrl('https://my-box.tailnet.ts.net')).toBe(false)
    expect(isEXELYNCloudUrl('not a url')).toBe(false)
    expect(isEXELYNCloudUrl(undefined)).toBe(false)
  })
})
