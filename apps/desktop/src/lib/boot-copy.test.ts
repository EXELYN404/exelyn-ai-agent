// @vitest-environment jsdom
import { atom } from 'nanostores'
import { afterEach, describe, expect, it } from 'vitest'

import { BUNDLED_LOCALES, TRANSLATIONS } from '@/i18n'
import { resetAppLocaleRegistry } from '@/i18n/registry'
import { setRuntimeI18nLocale } from '@/i18n/runtime'
import { providePortalPresentation } from '@/store/shell-presentation'

import { bootReadyCopy, bootStepCopy } from './boot-copy'

interface HostGlobals {
  __EXELYN_AUTH_REQUIRED__?: boolean
  __EXELYN_UI_SURFACE__?: string
  exelynDesktop?: unknown
}

const win = window as unknown as HostGlobals

function reset() {
  document.documentElement.removeAttribute('data-exelyn-desktop-host')
  delete win.__EXELYN_AUTH_REQUIRED__
  delete win.__EXELYN_UI_SURFACE__
  delete win.exelynDesktop
  providePortalPresentation(atom(false))
  resetAppLocaleRegistry()
  setRuntimeI18nLocale('en')
}

afterEach(reset)

describe('boot copy by host', () => {
  it('drops the Desktop wording in a browser tab (the Webapp)', () => {
    document.documentElement.dataset.exelynDesktopHost = 'browser'

    expect(bootStepCopy('startingEXELYNDesktop')).toBe('Starting EXELYN…')
    expect(bootStepCopy('startingDesktopConnection')).toBe('Starting connection')
    expect(bootReadyCopy()).toBe('EXELYN is ready')
  })

  it('drops it before the bridge writes the marker, from the serving globals', () => {
    win.__EXELYN_UI_SURFACE__ = 'webapp'

    expect(bootStepCopy('startingEXELYNDesktop')).toBe('Starting EXELYN…')
    expect(bootReadyCopy()).toBe('EXELYN is ready')
  })

  it('keeps the shipped Desktop wording in native Electron', () => {
    expect(bootStepCopy('startingEXELYNDesktop')).toBe('Starting EXELYN Desktop…')
    expect(bootStepCopy('startingDesktopConnection')).toBe('Starting desktop connection')
    expect(bootReadyCopy()).toBe('EXELYN Desktop is ready')
  })

  it('keeps the Desktop wording under the Electron preload despite a stale Webapp global', () => {
    win.exelynDesktop = {}
    win.__EXELYN_UI_SURFACE__ = 'webapp'

    expect(bootStepCopy('startingEXELYNDesktop')).toBe('Starting EXELYN Desktop…')
    expect(bootReadyCopy()).toBe('EXELYN Desktop is ready')
  })

  it('follows the host marker written after module import', () => {
    expect(bootStepCopy('startingEXELYNDesktop')).toBe('Starting EXELYN Desktop…')
    document.documentElement.dataset.exelynDesktopHost = 'browser'
    expect(bootStepCopy('startingEXELYNDesktop')).toBe('Starting EXELYN…')
  })
})

describe('boot.webapp locale coverage', () => {
  // Every bundled catalog carries a Webapp boot copy that actually drops the Desktop wording, so
  // no locale silently falls back to its classic string on the browser host.
  it.each(BUNDLED_LOCALES)('%s localizes the Webapp boot copy', locale => {
    const boot = TRANSLATIONS[locale].boot

    expect(boot.webapp.ready).not.toBe(boot.ready)
    expect(boot.webapp.steps.startingEXELYN).not.toBe(boot.steps.startingEXELYNDesktop)
    expect(boot.webapp.steps.startingConnection).not.toBe(boot.steps.startingDesktopConnection)
  })
})
