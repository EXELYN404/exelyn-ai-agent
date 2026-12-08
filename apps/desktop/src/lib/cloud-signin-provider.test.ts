// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest'

import { listenForCloudSignIn } from '@/lib/cloud-signin'
import { $desktopOnboarding, startCloudExelynSignIn } from '@/store/onboarding'

// Only a Exelyn sign-in is the Exelyn Cloud sign-in signal. A Cloud sign-in the user abandoned before
// its provider launched leaves nothing behind, so a later sign-in to another provider never tells
// the windows a Exelyn sign-in succeeded.

afterEach(() => {
  delete (window as { exelynDesktop?: unknown }).exelynDesktop
})

const settle = (id: string) => {
  const before = $desktopOnboarding.get()
  $desktopOnboarding.set({ ...before, flow: { provider: { id, name: id }, status: 'success' } as never })
  $desktopOnboarding.set(before)
}

it("an abandoned Cloud sign-in, then another provider's success, announces nothing", () => {
  const cloudSignInDone = vi.fn()
  ;(window as { exelynDesktop?: unknown }).exelynDesktop = {
    cloudSignInDone,
    onCloudSignedIn: () => () => undefined,
    onCloudSignInRequested: () => () => undefined,
    takeCloudSignInRequest: async () => false
  }
  const stop = listenForCloudSignIn(() => undefined)

  ;(startCloudExelynSignIn as (onSignedIn?: () => void) => void)(cloudSignInDone)
  // The user closed the overlay before the provider launched; later they sign in to another one.
  $desktopOnboarding.set({ ...$desktopOnboarding.get(), requested: false } as never)
  settle('openai-codex')
  expect(cloudSignInDone).not.toHaveBeenCalled()

  settle('exelyn')
  expect(cloudSignInDone).toHaveBeenCalledOnce()
  stop()
})
