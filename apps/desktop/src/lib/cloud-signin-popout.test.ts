// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest'

// Only the main window mounts onboarding: a pop-out's "Sign in to Exelyn" asks the main window to run
// the Exelyn sign-in (electron/cloud-signin-window.ts) instead of starting a flow nothing renders.

const aux = vi.hoisted(() => ({ value: true }))
const startCloudExelynSignIn = vi.hoisted(() => vi.fn(() => undefined))
const reconnectGateway = vi.hoisted(() => vi.fn(async () => undefined))

vi.mock(import('@/store/windows'), async importOriginal => ({
  ...(await importOriginal()),
  isAuxiliaryWindow: () => aux.value
}))
vi.mock(import('@/store/onboarding'), async importOriginal => ({
  ...(await importOriginal()),
  startCloudExelynSignIn
}))
vi.mock(import('@/store/gateway-reconnect'), async importOriginal => ({
  ...(await importOriginal()),
  reconnectGateway
}))

const { CloudSignInRequiredError } = await import('@/lib/browser-transport')
const { listenForCloudSignIn, offerExelynSignIn } = await import('@/lib/cloud-signin')
const { $notifications, clearNotifications } = await import('@/store/notifications')
const { $connectionsRegistry } = await import('@/store/connection-registry-state')
const { setGatewayState } = await import('@/store/session')
const { redialParkedCloudWindowMachine } = await import('@/store/window-machine-redial')
const { $desktopOnboarding } = await import('@/store/onboarding')

const exelynSignInSucceeds = () => {
  const before = $desktopOnboarding.get()
  $desktopOnboarding.set({ ...before, flow: { provider: { id: 'exelyn', name: 'Exelyn' }, status: 'success' } as never })
  $desktopOnboarding.set(before)
}

afterEach(() => {
  clearNotifications()
  vi.clearAllMocks()
  delete (window as { exelynDesktop?: unknown }).exelynDesktop
})

it("a pop-out's Sign in to Exelyn runs in the main window, which starts the Exelyn sign-in", async () => {
  const requestCloudSignIn = vi.fn()
  const queue = { pending: false }
  let poke: (() => void) | null = null
  const take = async () => ((queue.pending = false), true)
  ;(window as { exelynDesktop?: unknown }).exelynDesktop = {
    onCloudSignInRequested: (callback: () => void) => ((poke = callback), () => undefined),
    requestCloudSignIn: () => ((queue.pending = true), requestCloudSignIn()),
    takeCloudSignInRequest: async () => (queue.pending ? take() : false)
  }

  aux.value = true
  offerExelynSignIn(new CloudSignInRequiredError('owl', 'insufficient_scope'))
  $notifications.get()[0].action!.onClick()
  expect(requestCloudSignIn).toHaveBeenCalledOnce()
  expect(startCloudExelynSignIn).not.toHaveBeenCalled()

  // The main window was closed: main recreated it, and its renderer takes the queued request on mount.
  aux.value = false
  const stop = listenForCloudSignIn(() => undefined)
  await vi.waitFor(() => expect(startCloudExelynSignIn).toHaveBeenCalledOnce())
  // Taken once: a later poke with nothing queued starts nothing.
  poke!()
  await Promise.resolve()
  expect(startCloudExelynSignIn).toHaveBeenCalledOnce()
  stop()
})

// A pop-out opened on a Cloud machine whose login was refused is parked at its open: no row to
// click. The user's Sign in to Exelyn (run by the main window) is their request to reach it, so its
// success reaches every window, and the parked one redials; a window that is up stays as it is.
it("the main window's successful sign-in redials the pop-out parked on the refusal", async () => {
  let signedIn: (() => void) | null = null
  const cloudSignInDone = vi.fn(() => signedIn!())
  ;(window as { exelynDesktop?: unknown }).exelynDesktop = {
    cloudSignInDone,
    onCloudSignedIn: (callback: () => void) => ((signedIn = callback), () => undefined),
    onCloudSignInRequested: () => () => undefined,
    takeCloudSignInRequest: async () => true
  }
  $connectionsRegistry.set({
    connections: [
      { cloudAccountId: 'acct', cloudMachineId: 'm1', id: 'night-owl', kind: 'remote', label: 'Night owl' }
    ],
    primary: 'night-owl'
  } as never)
  setGatewayState('idle')

  aux.value = false
  const stop = listenForCloudSignIn(() => void redialParkedCloudWindowMachine())
  await vi.waitFor(() => expect(startCloudExelynSignIn).toHaveBeenCalledOnce())
  // The sign-in succeeded (the onboarding flow every Exelyn sign-in settles through).
  exelynSignInSucceeds()

  expect(cloudSignInDone).toHaveBeenCalledOnce()
  await vi.waitFor(() => expect(reconnectGateway).toHaveBeenCalledOnce())

  setGatewayState('open')
  signedIn!()
  await Promise.resolve()
  expect(reconnectGateway).toHaveBeenCalledOnce()
  stop()
  $connectionsRegistry.set(null)
})

// The prompt is not the only way to sign in: Settings → Machines or Providers, onboarding, or another
// window's prompt. Whichever ran it, a successful Exelyn sign-in is the one signal: every window
// retires its stale Sign in again prompt (which would otherwise stop the redial before it starts)
// and the window parked on the refusal redials.
it('a Exelyn sign-in from any entry point retires the stale prompt and redials the parked window', async () => {
  let signedIn: (() => void) | null = null
  const cloudSignInDone = vi.fn(() => signedIn!())
  ;(window as { exelynDesktop?: unknown }).exelynDesktop = {
    cloudSignInDone,
    onCloudSignedIn: (callback: () => void) => ((signedIn = callback), () => undefined),
    onCloudSignInRequested: () => () => undefined,
    takeCloudSignInRequest: async () => false
  }
  $connectionsRegistry.set({
    connections: [
      { cloudAccountId: 'acct', cloudMachineId: 'm1', id: 'night-owl', kind: 'remote', label: 'Night owl' }
    ],
    primary: 'night-owl'
  } as never)
  setGatewayState('idle')

  aux.value = false
  const stop = listenForCloudSignIn(() => void redialParkedCloudWindowMachine())
  offerExelynSignIn(new CloudSignInRequiredError('night-owl', 'insufficient_scope'))
  expect($notifications.get()).toHaveLength(1)

  // Signed in somewhere other than this prompt: its button was never pressed.
  exelynSignInSucceeds()

  expect(cloudSignInDone).toHaveBeenCalledOnce()
  expect($notifications.get()).toHaveLength(0)
  await vi.waitFor(() => expect(reconnectGateway).toHaveBeenCalled())
  expect(startCloudExelynSignIn).not.toHaveBeenCalled()
  stop()
  $connectionsRegistry.set(null)
})
