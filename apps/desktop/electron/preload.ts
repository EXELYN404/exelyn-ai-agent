import { contextBridge, ipcRenderer, webFrame, webUtils } from 'electron'

import { unwrapCloudSignInIpc } from '../../shared/src/cloud-signin-ipc'

import type { DesktopDefaultProfileChange, DesktopProfileRoute } from './desktop-profile'
import type { GatewayServiceBridge, GatewayServiceStatus } from './gateway-service-types'
import type { HudModifierApi, HudModifierStatus } from './hud-modifier-types'
import { customWindowControlsEnabled } from './window-controls'

// Which translucency the OS can back. Asked synchroexelynly because the renderer
// needs it before its first paint, and answered by main because deciding it
// needs `os.release()` — a sandboxed preload may only require electron, events,
// timers and url, so importing node:os here throws before contextBridge runs
// and takes the ENTIRE bridge down with it (window.exelynDesktop undefined =>
// "Desktop IPC bridge is unavailable"). No reply means no glass, which degrades
// to an ordinary opaque window rather than a page thinned over nothing.
const translucencySupport = ipcRenderer.sendSync('exelyn:translucency:support')
const hudWindowing = ipcRenderer.sendSync('exelyn:hud:windowing')
const hudNativeDrag = hudWindowing?.nativeDrag === true

const launchFlags: { localModels?: boolean; assumeFreshInstall?: boolean; launchId?: string } | undefined =
  ipcRenderer.sendSync('exelyn:feature-flags')

// Local, sanitized skin payload for the first renderer theme paint. This does
// not wait on `gateway.ready`, so an unreachable remote primary cannot force
// the built-in palette over the skin configured on this machine.
const localSkin = ipcRenderer.sendSync('exelyn:skin:local')

// This machine's UI preferences store (#145213), read before the first paint so
// a preference set in another window or in this machine's Webapp paints at once.
const uiPreferencesSnapshot = ipcRenderer.sendSync('exelyn:ui-preferences:snapshot')

contextBridge.exposeInMainWorld('exelynDesktop', {
  glassSupported: translucencySupport?.glass === true,
  translucencySupported: translucencySupport?.translucency === true,
  // Launch-flag fact: the app was started with --local, so the renderer may
  // show the local-models surfaces. Static for the window's lifetime.
  localModelsEnabled: launchFlags?.localModels === true,
  // Dev-only launch fact: an unpackaged app started with --fresh-install, so
  // onboarding treats this launch as a fresh install. Always false when packaged.
  assumeFreshInstall: launchFlags?.assumeFreshInstall === true,
  // This app launch's id: the same in every window until the app quits.
  launchId: typeof launchFlags?.launchId === 'string' ? launchFlags.launchId : undefined,
  localSkin: localSkin && typeof localSkin === 'object' ? localSkin : null,
  uiPreferences: {
    snapshot: uiPreferencesSnapshot && typeof uiPreferencesSnapshot === 'object' ? uiPreferencesSnapshot : null,
    read: () => ipcRenderer.invoke('exelyn:ui-preferences:read'),
    write: payload => ipcRenderer.invoke('exelyn:ui-preferences:write', payload),
    onChanged: callback => {
      const listener = (_event, snapshot) => callback(snapshot)
      ipcRenderer.on('exelyn:ui-preferences:changed', listener)

      return () => ipcRenderer.removeListener('exelyn:ui-preferences:changed', listener)
    }
  },
  getConnection: (profile, opts) => ipcRenderer.invoke('exelyn:connection', profile, opts).then(unwrapCloudSignInIpc),
  // Loopback origin that hosts YouTube's player for the file:// renderer.
  getEmbedHostOrigin: () => ipcRenderer.invoke('exelyn:embed-host:origin'),
  // Registry-scoped backend resolution: { connectionId, profile } → descriptor.
  getConnectionFor: payload => ipcRenderer.invoke('exelyn:connection:for', payload).then(unwrapCloudSignInIpc),
  getProfileRoutes: profiles => ipcRenderer.invoke('exelyn:plugin-profile-routes', profiles),
  revalidateConnection: () => ipcRenderer.invoke('exelyn:connection:revalidate'),
  getGatewayWsUrl: (profile, options) =>
    ipcRenderer
      .invoke('exelyn:gateway:ws-url', profile, options?.wake ? { wake: true } : undefined)
      .then(unwrapCloudSignInIpc),
  // Registry-scoped fresh WS URL: { connectionId, profile } → result shape of
  // getGatewayWsUrl, minted against that connection's backend.
  getGatewayWsUrlFor: payload => ipcRenderer.invoke('exelyn:gateway:ws-url-for', payload).then(unwrapCloudSignInIpc),
  // { connectionId, profile, pluginId, path } → one-use local plugin socket URL, null, or { refused: 'permission' }.
  getPluginWsUrl: payload => ipcRenderer.invoke('exelyn:plugin:ws-url', payload),
  // Union agent roster across every registered connection.
  getAgentRoster: () => ipcRenderer.invoke('exelyn:agents:roster'),
  openSessionWindow: (sessionId, opts) => ipcRenderer.invoke('exelyn:window:openSession', sessionId, opts),
  openSessionInTerminal: (sessionId, opts) => ipcRenderer.invoke('exelyn:window:openInTerminal', sessionId, opts),
  openWindow: (options?: DesktopProfileRoute) => ipcRenderer.invoke('exelyn:window:openInstance', options),
  openBrowserWindow: tabId => ipcRenderer.invoke('exelyn:window:openBrowser', tabId),
  windowRelay: {
    send: payload => ipcRenderer.send('exelyn:window:relay', payload),
    onMessage: callback => {
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on('exelyn:window:relay', listener)

      return () => ipcRenderer.removeListener('exelyn:window:relay', listener)
    }
  },
  onBrowserPopoutClosed: callback => {
    const listener = (_event, tabId) => callback(tabId)
    ipcRenderer.on('exelyn:browser-popout:closed', listener)

    return () => ipcRenderer.removeListener('exelyn:browser-popout:closed', listener)
  },
  claimAmbientCue: key => ipcRenderer.invoke('exelyn:ambient:claim', key),
  windowControls: {
    custom: customWindowControlsEnabled(),
    minimize: () => ipcRenderer.send('exelyn:window-control', 'minimize'),
    toggleMaximize: () => ipcRenderer.send('exelyn:window-control', 'toggle-maximize'),
    close: () => ipcRenderer.send('exelyn:window-control', 'close')
  },
  wakeIndicator: {
    getState: () => ipcRenderer.invoke('exelyn:wake-indicator:get'),
    setState: state => ipcRenderer.send('exelyn:wake-indicator:set', state),
    onState: callback => {
      const listener = (_event, state) => callback(state)
      ipcRenderer.on('exelyn:wake-indicator:state', listener)

      return () => ipcRenderer.removeListener('exelyn:wake-indicator:state', listener)
    }
  },
  chatOnboarding: {
    size: mode => ipcRenderer.send('exelyn:window:size', mode)
  },
  petOverlay: {
    // Main renderer → main process: window lifecycle + drag. `request` is
    // `{ bounds, screen }`; resolves with the screen bounds it actually used.
    open: request => ipcRenderer.invoke('exelyn:pet-overlay:open', request),
    close: () => ipcRenderer.invoke('exelyn:pet-overlay:close'),
    setBounds: bounds => ipcRenderer.send('exelyn:pet-overlay:set-bounds', bounds),
    setIgnoreMouse: ignore => ipcRenderer.send('exelyn:pet-overlay:ignore-mouse', ignore),
    // Flip the overlay focusable (and focus it) while the composer needs keys.
    setFocusable: focusable => ipcRenderer.send('exelyn:pet-overlay:set-focusable', focusable),
    // Main renderer → overlay (forwarded by main): push the latest pet state.
    pushState: payload => ipcRenderer.send('exelyn:pet-overlay:state', payload),
    // Overlay → main renderer (forwarded by main): pop back in / composer submit.
    control: payload => ipcRenderer.send('exelyn:pet-overlay:control', payload),
    // Overlay subscribes to state pushes.
    onState: callback => {
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on('exelyn:pet-overlay:state', listener)

      return () => ipcRenderer.removeListener('exelyn:pet-overlay:state', listener)
    },
    // Main renderer subscribes to overlay control messages.
    onControl: callback => {
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on('exelyn:pet-overlay:control', listener)

      return () => ipcRenderer.removeListener('exelyn:pet-overlay:control', listener)
    }
  },
  // HUD mode: the chrome-free floating chat. A full app renderer (own gateway)
  // sized as a floating bar, so it mounts the real composer. Main owns the
  // window; `onChanged` keeps every window's toggle truthful.
  hud: {
    nativeDrag: hudNativeDrag,
    windowing: {
      clientPlacement: hudWindowing?.clientPlacement !== false,
      controlDrag: hudWindowing?.controlDrag === true,
      nativeDrag: hudNativeDrag,
      solid: hudWindowing?.solid === true,
      workspaceTransfer: hudWindowing?.workspaceTransfer === true
    },
    open: request => ipcRenderer.invoke('exelyn:hud:open', request),
    close: () => ipcRenderer.invoke('exelyn:hud:close'),
    setIgnoreMouse: ignore => ipcRenderer.send('exelyn:hud:ignore-mouse', ignore),
    beginMove: () => ipcRenderer.send('exelyn:hud:begin-move'),
    endMove: () => ipcRenderer.send('exelyn:hud:end-move'),
    moveBy: delta => ipcRenderer.send('exelyn:hud:move-by', delta),
    setWorkspaceTransfer: transferring => ipcRenderer.send('exelyn:hud:workspace-transfer', transferring),
    setBounds: bounds => ipcRenderer.send('exelyn:hud:set-bounds', bounds),
    resetLayout: () => ipcRenderer.invoke('exelyn:hud:reset-layout'),
    // Whether the band covers the window below the bar. Main pairs it with the
    // user's translucency setting to decide the native frost (macOS vibrancy /
    // Windows 11 DWM backdrop) — see hudFrostFor.
    setFrost: showing => ipcRenderer.invoke('exelyn:hud:frost', showing),
    // The HUD tells main which session it is on; main hands that back to the
    // app window when the HUD closes, so the app can re-home onto it.
    setSession: sessionId => ipcRenderer.send('exelyn:hud:session', sessionId),
    onGoto: callback => {
      const listener = (_event, sessionId) => callback(sessionId)
      ipcRenderer.on('exelyn:hud:goto', listener)

      return () => ipcRenderer.removeListener('exelyn:hud:goto', listener)
    },
    onChanged: callback => {
      const listener = (_event, state) => callback(state)
      ipcRenderer.on('exelyn:hud:changed', listener)

      return () => ipcRenderer.removeListener('exelyn:hud:changed', listener)
    },
    // Linux only, and silent elsewhere: where the cursor is, in page
    // coordinates, or null when it has left the window. Stands in for the
    // mousemove that `setIgnoreMouseEvents(true, { forward: true })` delivers on
    // macOS and Windows but not here.
    onCursor: callback => {
      const listener = (_event, point) => callback(point)
      ipcRenderer.on('exelyn:hud:cursor', listener)

      return () => ipcRenderer.removeListener('exelyn:hud:cursor', listener)
    },
    // Main's game-overlay watch: whether a fullscreen app (a game) is under
    // the HUD, so the renderer can step back to the low-opacity overlay
    // treatment while one owns the screen.
    onGameOverlay: callback => {
      const listener = (_event, state) => callback(state)
      ipcRenderer.on('exelyn:hud:game-overlay', listener)

      return () => ipcRenderer.removeListener('exelyn:hud:game-overlay', listener)
    }
  },
  hudModifier: {
    getSettings: () => ipcRenderer.invoke('exelyn:hud-modifier:settings:get'),
    setEnabled: enabled => ipcRenderer.invoke('exelyn:hud-modifier:settings:set', enabled),
    openPermissionSettings: () => ipcRenderer.invoke('exelyn:hud-modifier:permission'),
    onStatus: callback => {
      const listener = (_event: Electron.IpcRendererEvent, status: HudModifierStatus) => callback(status)
      ipcRenderer.on('exelyn:hud-modifier:status', listener)

      return () => ipcRenderer.removeListener('exelyn:hud-modifier:status', listener)
    }
  } satisfies HudModifierApi,
  // macOS native screenshot gesture; captures require a main-issued request.
  screenshot:
    process.platform === 'darwin'
      ? {
          getSettings: () => ipcRenderer.invoke('exelyn:screenshot:settings:get'),
          setEnabled: enabled => ipcRenderer.invoke('exelyn:screenshot:settings:set', enabled),
          openPermissionSettings: kind => ipcRenderer.invoke('exelyn:screenshot:permission', kind),
          capture: requestId => ipcRenderer.invoke('exelyn:screenshot:capture', requestId),
          onStatus: callback => {
            const listener = (_event, status) => callback(status)
            ipcRenderer.on('exelyn:screenshot:status', listener)

            return () => ipcRenderer.removeListener('exelyn:screenshot:status', listener)
          },
          onRequest: callback => {
            const channel = 'exelyn:screenshot:request'
            const listener = (_event, requestId) => callback(requestId)

            if (ipcRenderer.listenerCount(channel) === 0) {
              ipcRenderer.send('exelyn:screenshot:subscribe', true)
            }

            ipcRenderer.on(channel, listener)

            return () => {
              ipcRenderer.removeListener(channel, listener)

              if (ipcRenderer.listenerCount(channel) === 0) {
                ipcRenderer.send('exelyn:screenshot:subscribe', false)
              }
            }
          }
        }
      : undefined,
  // Quick Entry: the global-hotkey mini composer window. Main owns the OS
  // shortcut + the persisted preference; the quick window only captures text
  // and hands it back, and the primary renderer submits it through the normal
  // prompt path.
  quickEntry: {
    getSettings: () => ipcRenderer.invoke('exelyn:quick-entry:settings:get'),
    setSettings: patch => ipcRenderer.invoke('exelyn:quick-entry:settings:set', patch),
    // Invoke returns the delivery result so the draft is not lost (#85590).
    submit: payload => ipcRenderer.invoke('exelyn:quick-entry:submit', payload),
    // Main cannot invoke the primary renderer, so it receives this ack (#85590).
    ackSubmit: (correlationId, result) => ipcRenderer.send('exelyn:quick-entry:ack', { correlationId, result }),
    dismiss: () => ipcRenderer.send('exelyn:quick-entry:dismiss'),
    // Primary renderer → main → quick window: gateway connection state + the
    // recent-session options the target picker offers. Main caches the latest
    // payload so a freshly spawned quick window starts from truth.
    pushState: payload => ipcRenderer.send('exelyn:quick-entry:state', payload),
    // Quick window subscribes to those pushes.
    onState: callback => {
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on('exelyn:quick-entry:state', listener)

      return () => ipcRenderer.removeListener('exelyn:quick-entry:state', listener)
    },
    // Main → primary renderer: a submit captured by the quick window.
    onSubmit: callback => {
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on('exelyn:quick-entry:submit', listener)

      return () => ipcRenderer.removeListener('exelyn:quick-entry:submit', listener)
    },
    // Main → quick window: you were just summoned (reset draft + refocus).
    onShown: callback => {
      const listener = () => callback()
      ipcRenderer.on('exelyn:quick-entry:shown', listener)

      return () => ipcRenderer.removeListener('exelyn:quick-entry:shown', listener)
    },
    // Main → quick window: the outcome of a submit whose relay already timed
    // out. Delivery is now KNOWN — reconcile the unknown state instead of
    // leaving the user to resend a prompt that may already be delivered.
    onLateResult: callback => {
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on('exelyn:quick-entry:late-result', listener)

      return () => ipcRenderer.removeListener('exelyn:quick-entry:late-result', listener)
    }
  },
  getBootProgress: () => ipcRenderer.invoke('exelyn:boot-progress:get'),
  getConnectionConfig: profile => ipcRenderer.invoke('exelyn:connection-config:get', profile),
  saveConnectionConfig: payload => ipcRenderer.invoke('exelyn:connection-config:save', payload),
  applyConnectionConfig: payload => ipcRenderer.invoke('exelyn:connection-config:apply', payload),
  testConnectionConfig: payload => ipcRenderer.invoke('exelyn:connection-config:test', payload),
  // Plugin SDK host.setProfileBackend / clearProfileBackend: main confirms
  // natively before a plugin's backend serves, or stops serving, a profile.
  setProfileBackend: payload => ipcRenderer.invoke('exelyn:profile-backend:set', payload),
  confirmSetProfileBackend: payload => ipcRenderer.invoke('exelyn:profile-backend:confirm-set', payload),
  clearProfileBackend: payload => ipcRenderer.invoke('exelyn:profile-backend:clear', payload),
  confirmClearProfileBackend: payload => ipcRenderer.invoke('exelyn:profile-backend:confirm-clear', payload),
  // Opt-in OS-keychain encryption for stored gateway secrets (default off —
  // see secret-storage-policy.ts). get never touches the OS keychain.
  getSecretStorageEncryption: () => ipcRenderer.invoke('exelyn:secret-storage:get'),
  setSecretStorageEncryption: (on: boolean) => ipcRenderer.invoke('exelyn:secret-storage:set', on),
  // v2 multi-connection registry: named agent sources (local / remote / cloud / ssh).
  connections: {
    list: () => ipcRenderer.invoke('exelyn:connections:list'),
    save: payload => ipcRenderer.invoke('exelyn:connections:save', payload),
    remove: id => ipcRenderer.invoke('exelyn:connections:remove', id),
    setPrimary: id => ipcRenderer.invoke('exelyn:connections:set-primary', id),
    setLaunchMode: mode => ipcRenderer.invoke('exelyn:connections:set-launch-mode', mode),
    setLastUsed: id => ipcRenderer.invoke('exelyn:connections:set-last-used', id),
    test: id => ipcRenderer.invoke('exelyn:connections:test', id),
    updateManaged: id => ipcRenderer.invoke('exelyn:connections:update-managed', id),
    // Fan out `exelyn update` to every eligible registered connection.
    // Optional excludeIds skips rows the caller updates through another path.
    updateAll: options => ipcRenderer.invoke('exelyn:connections:update-all', options),
    // Registry lifecycle push (main → renderer): a connection was removed or
    // materially edited, so secondaries scoped to it must be disposed (and,
    // for edits, re-dialed at the new target).
    onChanged: callback => {
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on('exelyn:connections:changed', listener)

      return () => ipcRenderer.removeListener('exelyn:connections:changed', listener)
    }
  },
  sshConfigHosts: () => ipcRenderer.invoke('exelyn:ssh-config:hosts'),
  sshResolveHost: host => ipcRenderer.invoke('exelyn:ssh-config:resolve', host),
  probeConnectionConfig: remoteUrl => ipcRenderer.invoke('exelyn:connection-config:probe', remoteUrl),
  // `options` lets a registry-editor draft sign in BEFORE it is saved: the
  // main process settles the draft's connection id up front so the login
  // window writes into the per-connection cookie jar the saved entry will
  // read (not the legacy shared jar an unsaved URL would fall back to).
  oauthLoginConnectionConfig: (remoteUrl, options) =>
    ipcRenderer.invoke('exelyn:connection-config:oauth-login', remoteUrl, options),
  oauthLogoutConnectionConfig: remoteUrl => ipcRenderer.invoke('exelyn:connection-config:oauth-logout', remoteUrl),
  // Exelyn Cloud: one system-browser sign-in powers discovery + silent
  // per-agent sign-in (portal token exchange).
  cloud: {
    status: () => ipcRenderer.invoke('exelyn:cloud:status'),
    login: () => ipcRenderer.invoke('exelyn:cloud:login'),
    cancelLogin: () => ipcRenderer.invoke('exelyn:cloud:login-cancel'),
    loginUrl: () => ipcRenderer.invoke('exelyn:cloud:login-url'),
    logout: () => ipcRenderer.invoke('exelyn:cloud:logout'),
    discover: () => ipcRenderer.invoke('exelyn:cloud:discover'),
    agentSignIn: (dashboardUrl, agentId) => ipcRenderer.invoke('exelyn:cloud:agent-sign-in', dashboardUrl, agentId)
  },
  profile: {
    getDefault: () => ipcRenderer.invoke('exelyn:profile:default:get'),
    setDefault: (route: DesktopProfileRoute) => ipcRenderer.invoke('exelyn:profile:default:set', route),
    onDefaultChanged: (callback: (route: DesktopProfileRoute | null, change?: DesktopDefaultProfileChange) => void) => {
      const listener = (
        _event: Electron.IpcRendererEvent,
        route: DesktopProfileRoute | null,
        change?: DesktopDefaultProfileChange
      ) => callback(route, change)
      ipcRenderer.on('exelyn:profile:default:changed', listener)

      return () => ipcRenderer.removeListener('exelyn:profile:default:changed', listener)
    },
    get: () => ipcRenderer.invoke('exelyn:profile:get'),
    remember: name => ipcRenderer.invoke('exelyn:profile:remember', name),
    importConnections: (record: Record<string, string>) =>
      ipcRenderer.invoke('exelyn:profile:connections:import', record),
    rememberConnection: (connectionId: string, profile: string) =>
      ipcRenderer.invoke('exelyn:profile:connections:remember', connectionId, profile),
    set: name => ipcRenderer.invoke('exelyn:profile:set', name)
  },
  // Main answers with its envelope (apps/shared/src/cloud-signin-ipc.ts): the
  // remote body, a refused Cloud sign-in, or an expected 404 (which Electron
  // would otherwise log with a stack), each its own variant, never by shape.
  api: request => ipcRenderer.invoke('exelyn:api', request).then(unwrapCloudSignInIpc),
  notify: payload => ipcRenderer.invoke('exelyn:notify', payload),
  notifySupported: () => ipcRenderer.invoke('exelyn:notify:supported'),
  claimStartupLatency: () => ipcRenderer.invoke('exelyn:startup-latency:claim'),
  requestMicrophoneAccess: () => ipcRenderer.invoke('exelyn:requestMicrophoneAccess'),
  readWindowBelow: () => ipcRenderer.invoke('exelyn:window:readBelow'),
  readFileDataUrl: filePath => ipcRenderer.invoke('exelyn:readFileDataUrl', filePath),
  readFileDataUrlForAttach: filePath => ipcRenderer.invoke('exelyn:readFileDataUrlForAttach', filePath),
  dataUrlReadMax: {
    get: () => ipcRenderer.invoke('exelyn:data-url-read-max:get'),
    set: maxMb => ipcRenderer.invoke('exelyn:data-url-read-max:set', maxMb)
  },
  readFileText: filePath => ipcRenderer.invoke('exelyn:readFileText', filePath),
  readPluginSource: (filePath: string) => ipcRenderer.invoke('exelyn:readPluginSource', filePath),
  selectPaths: options => ipcRenderer.invoke('exelyn:selectPaths', options),
  selectSavePath: options => ipcRenderer.invoke('exelyn:selectSavePath', options),
  saveTextFileAs: request => ipcRenderer.invoke('exelyn:saveTextFileAs', request),
  writeClipboard: text => ipcRenderer.invoke('exelyn:writeClipboard', text),
  readClipboard: () => ipcRenderer.invoke('exelyn:readClipboard'),
  saveGatewayFile: payload => ipcRenderer.invoke('exelyn:saveGatewayFile', payload),
  saveImageFromUrl: url => ipcRenderer.invoke('exelyn:saveImageFromUrl', url),
  contextMenuEdit: command => ipcRenderer.invoke('exelyn:context-menu:edit', command),
  contextMenuCopyImage: () => ipcRenderer.invoke('exelyn:context-menu:copy-image'),
  contextMenuSpellcheck: action => ipcRenderer.invoke('exelyn:context-menu:spellcheck', action),
  contextMenuGuestAddWord: payload => ipcRenderer.invoke('exelyn:context-menu:guest-add-word', payload),
  spellcheckDictionary: (op, word) => ipcRenderer.invoke('exelyn:spellcheck:dictionary', { op, word }),
  onContextMenuSpellcheck: callback => {
    const listener = (_event, payload) => callback(payload)
    ipcRenderer.on('exelyn:context-menu-spellcheck', listener)

    return () => ipcRenderer.removeListener('exelyn:context-menu-spellcheck', listener)
  },
  saveImageBuffer: (data, ext, name) => ipcRenderer.invoke('exelyn:saveImageBuffer', { data, ext, name }),
  capturePreview: payload => ipcRenderer.invoke('exelyn:capturePreview', payload),
  savePastedText: text => ipcRenderer.invoke('exelyn:savePastedText', { text }),
  saveClipboardImage: () => ipcRenderer.invoke('exelyn:saveClipboardImage'),
  getPathForFile: file => {
    try {
      return webUtils.getPathForFile(file) || ''
    } catch {
      return ''
    }
  },
  normalizePreviewTarget: (target, baseDir) => ipcRenderer.invoke('exelyn:normalizePreviewTarget', target, baseDir),
  watchPreviewFile: url => ipcRenderer.invoke('exelyn:watchPreviewFile', url),
  watchDirectory: dir => ipcRenderer.invoke('exelyn:watchDirectory', dir),
  stopPreviewFileWatch: id => ipcRenderer.invoke('exelyn:stopPreviewFileWatch', id),
  setActiveWork: payload => ipcRenderer.send('exelyn:active-work', payload),
  scheduleStreamWorkWake: (token, delayMs) => ipcRenderer.send('exelyn:stream-work-wake', { token, delayMs }),
  onStreamWorkWake: callback => {
    const listener = (_event, token) => callback(token)
    ipcRenderer.on('exelyn:stream-work-ready', listener)

    return () => ipcRenderer.removeListener('exelyn:stream-work-ready', listener)
  },
  setTitleBarTheme: payload => ipcRenderer.send('exelyn:titlebar-theme', payload),
  setNativeTheme: mode => ipcRenderer.send('exelyn:native-theme', mode),
  setTranslucency: payload => ipcRenderer.send('exelyn:translucency', payload),
  setKeepAwake: mode => ipcRenderer.send('exelyn:keep-awake', mode),
  // Once per computer, after a timed sleep interrupted a turn with keep-awake off.
  onKeepAwakeOffer: callback => {
    const listener = () => callback()
    ipcRenderer.on('exelyn:keep-awake-offer', listener)

    return () => ipcRenderer.removeListener('exelyn:keep-awake-offer', listener)
  },
  minimizeToTray: {
    get: () => ipcRenderer.invoke('exelyn:minimize-to-tray:get'),
    set: on => ipcRenderer.invoke('exelyn:minimize-to-tray:set', on),
    onChanged: callback => {
      const listener = (_event, status) => callback(status)
      ipcRenderer.on('exelyn:minimize-to-tray:changed', listener)

      return () => ipcRenderer.removeListener('exelyn:minimize-to-tray:changed', listener)
    }
  },
  gatewayService: {
    get: () => ipcRenderer.invoke('exelyn:gateway-service:get'),
    set: enabled => ipcRenderer.invoke('exelyn:gateway-service:set', enabled),
    onChanged: callback => {
      const listener = (_event: unknown, status: GatewayServiceStatus) => callback(status)
      ipcRenderer.on('exelyn:gateway-service:changed', listener)

      return () => ipcRenderer.removeListener('exelyn:gateway-service:changed', listener)
    }
  } satisfies GatewayServiceBridge,
  setDisableF12: blocked => ipcRenderer.send('exelyn:devtools:disable-f12', blocked),
  setF12ShortcutActive: active => ipcRenderer.send('exelyn:f12ShortcutActive', Boolean(active)),
  onF12Shortcut: callback => {
    const listener = (_event, input) => callback(input)
    ipcRenderer.on('exelyn:f12-shortcut', listener)

    return () => ipcRenderer.removeListener('exelyn:f12-shortcut', listener)
  },
  setPreviewShortcutActive: active => ipcRenderer.send('exelyn:previewShortcutActive', Boolean(active)),
  setPreviewGuestHidden: (webContentsId, hidden) =>
    ipcRenderer.send('exelyn:preview-guest-hidden', { webContentsId, hidden: Boolean(hidden) }),
  beginPreviewGuestActivity: webContentsId => ipcRenderer.invoke('exelyn:preview-guest-activity:begin', webContentsId),
  endPreviewGuestActivity: token => ipcRenderer.invoke('exelyn:preview-guest-activity:end', token),
  executePreviewGuestScript: (token, code) => ipcRenderer.invoke('exelyn:preview-guest-activity:script', token, code),
  syncPreviewSignins: request => ipcRenderer.invoke('exelyn:preview-signins:sync', request),
  migratePreviewSigninsForProfile: (request: { oldProfile: string; newProfile: string }) =>
    ipcRenderer.invoke('exelyn:preview-signins:profile-renamed', request),
  dropPreviewSigninsForProfile: (request: { profile: string }) =>
    ipcRenderer.invoke('exelyn:preview-signins:profile-deleted', request),
  openExternal: url => ipcRenderer.invoke('exelyn:openExternal', url),
  freeTierChallenge: {
    // Load the account service's challenge page in a hidden window (revealed
    // only if the page asks for the human). Resolves with how it ended.
    run: request => ipcRenderer.invoke('exelyn:freeTierChallenge:run', request)
  },
  mcpOauth: {
    // One-shot loopback listener for MCP OAuth against remote backends: bind
    // on this machine, hand redirectUri to mcp.servers.oauth.start, then wait
    // for the provider redirect and relay code/state via oauth.callback.
    listen: () => ipcRenderer.invoke('exelyn:mcp-oauth:listen'),
    wait: (id, timeoutMs) => ipcRenderer.invoke('exelyn:mcp-oauth:wait', id, timeoutMs),
    cancel: id => ipcRenderer.invoke('exelyn:mcp-oauth:cancel', id)
  },
  openPreviewInBrowser: url => ipcRenderer.invoke('exelyn:openPreviewInBrowser', url),
  reachPreviewUrl: url => ipcRenderer.invoke('exelyn:preview:reach', url),
  setActiveConnectionRoute: route => ipcRenderer.send('exelyn:connection:active-route', route),
  fetchLinkTitle: url => ipcRenderer.invoke('exelyn:fetchLinkTitle', url),
  resolveFavicon: url => ipcRenderer.invoke('exelyn:resolveFavicon', url),
  sanitizeWorkspaceCwd: cwd => ipcRenderer.invoke('exelyn:workspace:sanitize', cwd),
  settings: {
    getDefaultProjectDir: () => ipcRenderer.invoke('exelyn:setting:defaultProjectDir:get'),
    setDefaultProjectDir: dir => ipcRenderer.invoke('exelyn:setting:defaultProjectDir:set', dir),
    pickDefaultProjectDir: () => ipcRenderer.invoke('exelyn:setting:defaultProjectDir:pick')
  },
  preparedSubmissions: {
    read: () => ipcRenderer.invoke('exelyn:prepared-submissions:read'),
    update: (key, entry) => ipcRenderer.invoke('exelyn:prepared-submissions:update', key, entry),
    compareAndSet: (key, expected, entry) =>
      ipcRenderer.invoke('exelyn:prepared-submissions:compare-and-set', key, expected, entry)
  },
  zoom: {
    // Current zoom of this window, as { level, percent }.
    get: () => ipcRenderer.invoke('exelyn:zoom:get'),
    // Synchroexelyn zoom factor (1 = 100%). Coordinate math needs it in the
    // same tick as the event it converts, so no IPC round-trip here.
    factor: () => webFrame.getZoomFactor(),
    setPercent: percent => ipcRenderer.send('exelyn:zoom:set-percent', percent),
    // Fires on every zoom change, including the Ctrl/Cmd +/-/0 shortcuts,
    // so the settings UI can stay in sync with the keyboard.
    onChanged: callback => {
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on('exelyn:zoom:changed', listener)

      return () => ipcRenderer.removeListener('exelyn:zoom:changed', listener)
    }
  },
  revealLogs: () => ipcRenderer.invoke('exelyn:logs:reveal'),
  getRecentLogs: () => ipcRenderer.invoke('exelyn:logs:recent'),
  // Fire-and-forget: persists a renderer error-boundary catch (with component
  // stack) to desktop.log so crashes survive the window (#79428).
  reportRendererError: report => ipcRenderer.send('exelyn:logs:renderer-error', report),
  logLine: (line: string): void => ipcRenderer.send('exelyn:logs:renderer-line', line),
  readDir: dirPath => ipcRenderer.invoke('exelyn:fs:readDir', dirPath),
  gitRoot: startPath => ipcRenderer.invoke('exelyn:fs:gitRoot', startPath),
  revealPath: targetPath => ipcRenderer.invoke('exelyn:fs:reveal', targetPath),
  openDir: dirPath => ipcRenderer.invoke('exelyn:fs:openDir', dirPath),
  desktopPluginsRoot: () => ipcRenderer.invoke('exelyn:fs:desktopPluginsRoot'),
  reconcileDesktopPlugins: async () => (await ipcRenderer.invoke('exelyn:fs:reconcileDesktopPlugins')).published,
  reconcileDesktopPluginsReport: () => ipcRenderer.invoke('exelyn:fs:reconcileDesktopPlugins'),
  logsRoot: (profile?: string) => ipcRenderer.invoke('exelyn:fs:logsRoot', profile),
  renamePath: (targetPath, newName) => ipcRenderer.invoke('exelyn:fs:rename', targetPath, newName),
  writeTextFile: (filePath, content) => ipcRenderer.invoke('exelyn:fs:writeText', filePath, content),
  trashPath: targetPath => ipcRenderer.invoke('exelyn:fs:trash', targetPath),
  pluginFiles: {
    request: (pluginId, labels) => ipcRenderer.invoke('exelyn:pluginFiles:request', pluginId, labels),
    grants: pluginId => ipcRenderer.invoke('exelyn:pluginFiles:grants', pluginId),
    revoke: (pluginId, folderId) => ipcRenderer.invoke('exelyn:pluginFiles:revoke', pluginId, folderId),
    op: (pluginId, request) => ipcRenderer.invoke('exelyn:pluginFiles:op', pluginId, request),
    onChanged: callback => {
      const listener = (_event, change) => callback(change)
      ipcRenderer.on('exelyn:pluginFiles:changed', listener)

      return () => ipcRenderer.removeListener('exelyn:pluginFiles:changed', listener)
    }
  },
  git: {
    worktreeList: repoPath => ipcRenderer.invoke('exelyn:git:worktreeList', repoPath),
    worktreeAdd: (repoPath, options) => ipcRenderer.invoke('exelyn:git:worktreeAdd', repoPath, options),
    worktreeRemove: (repoPath, worktreePath, options) =>
      ipcRenderer.invoke('exelyn:git:worktreeRemove', repoPath, worktreePath, options),
    branchSwitch: (repoPath, branch) => ipcRenderer.invoke('exelyn:git:branchSwitch', repoPath, branch),
    branchList: repoPath => ipcRenderer.invoke('exelyn:git:branchList', repoPath),
    baseBranchList: repoPath => ipcRenderer.invoke('exelyn:git:baseBranchList', repoPath),
    repoStatus: repoPath => ipcRenderer.invoke('exelyn:git:repoStatus', repoPath),
    fileDiff: (repoPath, filePath) => ipcRenderer.invoke('exelyn:git:fileDiff', repoPath, filePath),
    scanRepos: (roots, options) => ipcRenderer.invoke('exelyn:git:scanRepos', roots, options),
    review: {
      list: (repoPath, scope, baseRef) => ipcRenderer.invoke('exelyn:git:review:list', repoPath, scope, baseRef),
      diff: (repoPath, filePath, scope, baseRef, staged) =>
        ipcRenderer.invoke('exelyn:git:review:diff', repoPath, filePath, scope, baseRef, staged),
      stage: (repoPath, filePath) => ipcRenderer.invoke('exelyn:git:review:stage', repoPath, filePath),
      unstage: (repoPath, filePath) => ipcRenderer.invoke('exelyn:git:review:unstage', repoPath, filePath),
      revert: (repoPath, filePath) => ipcRenderer.invoke('exelyn:git:review:revert', repoPath, filePath),
      revParse: (repoPath, ref) => ipcRenderer.invoke('exelyn:git:review:revParse', repoPath, ref),
      commit: (repoPath, message, push) => ipcRenderer.invoke('exelyn:git:review:commit', repoPath, message, push),
      commitContext: repoPath => ipcRenderer.invoke('exelyn:git:review:commitContext', repoPath),
      push: repoPath => ipcRenderer.invoke('exelyn:git:review:push', repoPath),
      shipInfo: repoPath => ipcRenderer.invoke('exelyn:git:review:shipInfo', repoPath),
      prList: (repoPath, branches, numbers) =>
        ipcRenderer.invoke('exelyn:git:review:prList', repoPath, branches, numbers),
      createPr: repoPath => ipcRenderer.invoke('exelyn:git:review:createPr', repoPath)
    }
  },
  terminal: {
    attach: id => ipcRenderer.invoke('exelyn:terminal:attach', id),
    cwd: id => ipcRenderer.invoke('exelyn:terminal:cwd', id),
    dispose: id => ipcRenderer.invoke('exelyn:terminal:dispose', id),
    resize: (id, size) => ipcRenderer.invoke('exelyn:terminal:resize', id, size),
    start: options => ipcRenderer.invoke('exelyn:terminal:start', options),
    write: (id, data) => ipcRenderer.invoke('exelyn:terminal:write', id, data),
    onData: (id, callback) => {
      const channel = `exelyn:terminal:${id}:data`
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on(channel, listener)

      return () => ipcRenderer.removeListener(channel, listener)
    },
    onExit: (id, callback) => {
      const channel = `exelyn:terminal:${id}:exit`
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on(channel, listener)

      return () => ipcRenderer.removeListener(channel, listener)
    }
  },
  userDevice: {
    state: () => ipcRenderer.invoke('exelyn:user-device:state'),
    setMode: mode => ipcRenderer.invoke('exelyn:user-device:set-mode', mode),
    authorize: params => ipcRenderer.invoke('exelyn:user-device:authorize', params),
    grant: (sessionId, scope) => ipcRenderer.invoke('exelyn:user-device:grant', sessionId, scope),
    exec: params => ipcRenderer.invoke('exelyn:user-device:exec', params),
    cancel: params => ipcRenderer.invoke('exelyn:user-device:cancel', params),
    release: params => ipcRenderer.invoke('exelyn:user-device:release', params),
    onChanged: callback => {
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on('exelyn:user-device:changed', listener)

      return () => ipcRenderer.removeListener('exelyn:user-device:changed', listener)
    }
  },
  onClosePreviewRequested: callback => {
    const listener = () => callback()
    ipcRenderer.on('exelyn:close-preview-requested', listener)

    return () => ipcRenderer.removeListener('exelyn:close-preview-requested', listener)
  },
  onPreviewNav: callback => {
    const listener = (_event, command) => callback(command)
    ipcRenderer.on('exelyn:preview-nav', listener)

    return () => ipcRenderer.removeListener('exelyn:preview-nav', listener)
  },
  onOpenFolderRequested: callback => {
    const listener = () => callback()
    ipcRenderer.on('exelyn:open-folder-requested', listener)

    return () => ipcRenderer.removeListener('exelyn:open-folder-requested', listener)
  },
  onOpenUpdatesRequested: callback => {
    const listener = () => callback()
    ipcRenderer.on('exelyn:open-updates', listener)

    return () => ipcRenderer.removeListener('exelyn:open-updates', listener)
  },
  onDeepLink: callback => {
    const listener = (_event, payload) => callback(payload)
    ipcRenderer.on('exelyn:deep-link', listener)

    return () => ipcRenderer.removeListener('exelyn:deep-link', listener)
  },
  signalDeepLinkReady: () => ipcRenderer.invoke('exelyn:deep-link-ready'),
  // A pop-out's Sign in to Exelyn: the main window runs it (electron/cloud-signin-window.ts).
  requestCloudSignIn: () => ipcRenderer.send('exelyn:cloud-signin:request'),
  takeCloudSignInRequest: () => ipcRenderer.invoke('exelyn:cloud-signin:take'),
  onCloudSignInRequested: callback => {
    const listener = () => callback()
    ipcRenderer.on('exelyn:cloud-signin:start', listener)

    return () => ipcRenderer.removeListener('exelyn:cloud-signin:start', listener)
  },
  // The main window's sign-in succeeded: every window hears it (a parked Cloud machine redials).
  cloudSignInDone: () => ipcRenderer.send('exelyn:cloud-signin:done'),
  onCloudSignedIn: callback => {
    const listener = () => callback()
    ipcRenderer.on('exelyn:cloud-signin:signed-in', listener)

    return () => ipcRenderer.removeListener('exelyn:cloud-signin:signed-in', listener)
  },
  probePluginRepo: payload => ipcRenderer.invoke('exelyn:plugin:probe', payload),
  installDesktopPlugin: payload => ipcRenderer.invoke('exelyn:plugin:installDesktop', payload),
  removeDesktopPlugin: payload => ipcRenderer.invoke('exelyn:plugin:removeDesktop', payload),
  onWindowStateChanged: callback => {
    const listener = (_event, payload) => callback(payload)
    ipcRenderer.on('exelyn:window-state-changed', listener)

    return () => ipcRenderer.removeListener('exelyn:window-state-changed', listener)
  },
  onFocusSession: callback => {
    const listener = (_event, sessionId) => callback(sessionId)
    ipcRenderer.on('exelyn:focus-session', listener)

    return () => ipcRenderer.removeListener('exelyn:focus-session', listener)
  },
  onNotificationAction: callback => {
    const listener = (_event, payload) => callback(payload)
    ipcRenderer.on('exelyn:notification-action', listener)

    return () => ipcRenderer.removeListener('exelyn:notification-action', listener)
  },
  onNotificationActivate: callback => {
    const listener = (_event, payload) => callback(payload)
    ipcRenderer.on('exelyn:notification-activate', listener)

    return () => ipcRenderer.removeListener('exelyn:notification-activate', listener)
  },
  onExternalOpenFailed: callback => {
    const listener = (_event, payload) => callback(payload)
    ipcRenderer.on('exelyn:external-open-failed', listener)

    return () => ipcRenderer.removeListener('exelyn:external-open-failed', listener)
  },
  onPreviewFileChanged: callback => {
    const listener = (_event, payload) => callback(payload)
    ipcRenderer.on('exelyn:preview-file-changed', listener)

    return () => ipcRenderer.removeListener('exelyn:preview-file-changed', listener)
  },
  onBackendExit: callback => {
    const listener = (_event, payload) => callback(payload)
    ipcRenderer.on('exelyn:backend-exit', listener)

    return () => ipcRenderer.removeListener('exelyn:backend-exit', listener)
  },
  // Soft gateway-mode apply finished tearing down the primary backend. Renderer
  // should wipe session lists + re-dial without a window reload. `detail.profile`
  // names the one profile whose route moved (a plugin's setProfileBackend).
  onConnectionApplied: callback => {
    const listener = (_event, detail) => callback(detail && typeof detail === 'object' ? detail : {})
    ipcRenderer.on('exelyn:connection:applied', listener)

    return () => ipcRenderer.removeListener('exelyn:connection:applied', listener)
  },
  onPowerResume: callback => {
    const listener = () => callback()
    ipcRenderer.on('exelyn:power-resume', listener)

    return () => ipcRenderer.removeListener('exelyn:power-resume', listener)
  },
  // AC ↔ battery transitions; renderers slow their backstop polls on battery.
  getOnBattery: () => ipcRenderer.invoke('exelyn:power-battery:get'),
  onBatteryChanged: callback => {
    const listener = (_event, onBattery) => callback(Boolean(onBattery))
    ipcRenderer.on('exelyn:power-battery', listener)

    return () => ipcRenderer.removeListener('exelyn:power-battery', listener)
  },
  // Whether the user is at this computer, by the OS idle clock where one is trustworthy.
  presence: {
    get: () => ipcRenderer.invoke('exelyn:presence:get'),
    onChange: callback => {
      const listener = (_event, snapshot) => callback(snapshot)
      ipcRenderer.on('exelyn:presence', listener)

      return () => ipcRenderer.removeListener('exelyn:presence', listener)
    }
  },
  onBootProgress: callback => {
    const listener = (_event, payload) => callback(payload)
    ipcRenderer.on('exelyn:boot-progress', listener)

    return () => ipcRenderer.removeListener('exelyn:boot-progress', listener)
  },
  // First-launch bootstrap progress -- emitted by the install.ps1 stage
  // runner in main.ts (apps/desktop/electron/bootstrap-runner.ts).
  // Renderer's install overlay subscribes to live events and queries the
  // current snapshot via getBootstrapState() to recover after a devtools
  // reload mid-bootstrap.
  getBootstrapState: () => ipcRenderer.invoke('exelyn:bootstrap:get'),
  probeLocalBackend: () => ipcRenderer.invoke('exelyn:local-backend:probe'),
  continueBootstrapLocal: () => ipcRenderer.invoke('exelyn:bootstrap:continue-local'),
  recycleBackend: profile => ipcRenderer.invoke('exelyn:backend:recycle', profile),
  resetBootstrap: () => ipcRenderer.invoke('exelyn:bootstrap:reset'),
  updateHold: {
    recheck: () => ipcRenderer.invoke('exelyn:update-hold:recheck'),
    quit: () => ipcRenderer.invoke('exelyn:update-hold:quit'),
    startAnyway: (request: { holdId: string; confirmed: true }) =>
      ipcRenderer.invoke('exelyn:update-hold:start-anyway', request)
  },
  repairBootstrap: () => ipcRenderer.invoke('exelyn:bootstrap:repair'),
  cancelBootstrap: () => ipcRenderer.invoke('exelyn:bootstrap:cancel'),
  onBootstrapEvent: callback => {
    const listener = (_event, payload) => callback(payload)
    ipcRenderer.on('exelyn:bootstrap:event', listener)

    return () => ipcRenderer.removeListener('exelyn:bootstrap:event', listener)
  },
  getVersion: (scope?: { connectionId?: string; profile?: string }) => ipcRenderer.invoke('exelyn:version', scope),
  relaunchApp: () => ipcRenderer.invoke('exelyn:app:relaunch'),
  getMachineProfile: () => ipcRenderer.invoke('exelyn:machine:profile'),
  getRemoteDisplayReason: () => ipcRenderer.invoke('exelyn:get-remote-display-reason'),
  uninstall: {
    summary: () => ipcRenderer.invoke('exelyn:uninstall:summary'),
    run: mode => ipcRenderer.invoke('exelyn:uninstall:run', { mode }),
    openAppsSettings: () => ipcRenderer.invoke('exelyn:uninstall:openAppsSettings')
  },
  updates: {
    check: opts => ipcRenderer.invoke('exelyn:updates:check', opts),
    apply: opts => ipcRenderer.invoke('exelyn:updates:apply', opts),
    setChannel: name => ipcRenderer.invoke('exelyn:updates:channel:set', name),
    getPrestage: () => ipcRenderer.invoke('exelyn:updates:prestage:get'),
    setPrestage: enabled => ipcRenderer.invoke('exelyn:updates:prestage:set', enabled),
    onStatus: callback => {
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on('exelyn:updates:status', listener)

      return () => ipcRenderer.removeListener('exelyn:updates:status', listener)
    },
    onProgress: callback => {
      const listener = (_event, payload) => callback(payload)
      ipcRenderer.on('exelyn:updates:progress', listener)

      return () => ipcRenderer.removeListener('exelyn:updates:progress', listener)
    },
    takePendingRun: () => ipcRenderer.invoke('exelyn:updates:metric:take'),
    ackPendingRun: sent => ipcRenderer.invoke('exelyn:updates:metric:ack', sent),
    onPendingRun: callback => {
      const listener = () => callback()
      ipcRenderer.on('exelyn:updates:metric:pending', listener)

      return () => ipcRenderer.removeListener('exelyn:updates:metric:pending', listener)
    }
  },
  desktopMetrics: {
    setEnabled: (on, profile) => ipcRenderer.invoke('exelyn:desktop-metrics:set-enabled', on, profile),
    takeRendererCrashes: () => ipcRenderer.invoke('exelyn:desktop-metrics:crash:take'),
    ackRendererCrashes: sent => ipcRenderer.invoke('exelyn:desktop-metrics:crash:ack', sent)
  },
  themes: {
    fetchMarketplace: id => ipcRenderer.invoke('exelyn:vscode-theme:fetch', id),
    searchMarketplace: query => ipcRenderer.invoke('exelyn:vscode-theme:search', query)
  },
  // Find-in-page (Ctrl/Cmd+F): delegates to Electron's
  // webContents.findInPage on the IPC sender's window so a Cmd+F pressed
  // in a secondary session window searches THAT window, not the primary.
  // `onFoundInPage` returns the unsubscribe fn; the renderer wires it via
  // `initFindInPageListener` in store/find-in-page.ts and tears it down
  // when the FindBar unmounts.
  findInPage: (query, options) => ipcRenderer.invoke('exelyn:find-in-page', query, options),
  stopFindInPage: () => ipcRenderer.invoke('exelyn:stop-find-in-page'),
  onFoundInPage: callback => {
    const listener = (_event, result) => callback(result)
    ipcRenderer.on('exelyn:found-in-page', listener)

    return () => ipcRenderer.removeListener('exelyn:found-in-page', listener)
  },
  // Main-process `before-input-event` forwards Ctrl/Cmd+F here so renderer
  // can open the FindBar even when the GTK compositor has already grabbed
  // the chord at the windowing layer (#81727).
  onOpenFindBarRequested: callback => {
    const listener = () => callback()
    ipcRenderer.on('exelyn:open-find-bar', listener)

    return () => ipcRenderer.removeListener('exelyn:open-find-bar', listener)
  }
})
