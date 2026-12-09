/**
 * Which persisted keys are machine-level UI preferences (#145213).
 *
 * Only these leave localStorage for the machine's shared store, so native
 * Desktop and every browser that opens this machine's Webapp show the same
 * choices. Scoped families keep their scope inside the key name (a
 * `….profile.<name>` or per-connection suffix): only the location changes.
 *
 * Deliberately NOT here (they stay in this browser/window):
 * - credentials, grants and connection config: gateway registry, custom model
 *   endpoints, plugin decisions and preview-script grants, embed permissions;
 * - per-window or per-device runtime state: layout tree, open tiles and tabs,
 *   last route/session, scroll, zoom, pet and popout geometry, keep-awake;
 * - drafts, queues, journals and caches: composer queue, in-flight turns,
 *   pending/prepared submissions, previews, pricing, backend skin cache, the
 *   "provider configured" onboarding cache (each backend answers that itself);
 * - one-off notices: butterbar, update and real-profile prompts.
 */

const SHARED_KEYS: ReadonlySet<string> = new Set([
  // Appearance.
  'exelyn-desktop-theme-v2',
  'exelyn-desktop-mode-v1',
  'exelyn-desktop-profile-themes-v1',
  'exelyn-desktop-profile-modes-v1',
  'exelyn-desktop-user-themes-v1',
  'exelyn.desktop.backdrop.v1',
  'exelyn.desktop.chat-text-scale.v1',
  'exelyn.desktop.interfaceMode.v1',
  'exelyn.desktop.portalAccent.v1',
  'exelyn.desktop.portalArtwork.v1',
  'exelyn.desktop.portalDensity.v1',
  'exelyn.desktop.portalReadingWidth.v1',
  'exelyn.desktop.textDirection',
  'exelyn.desktop.translucency.v2',
  'exelyn.desktop.user-bubble-transparency.v1',
  // Sessions sidebar and profile rail.
  'exelyn.desktop.agentShell.v1',
  'exelyn.desktop.agentsGroupedByWorkspace',
  'exelyn.desktop.profileColors',
  'exelyn.desktop.profileOrder',
  'exelyn.desktop.profileRailVisible',
  'exelyn.desktop.sessionListDensity',
  'exelyn.desktop.sessionOrder',
  'exelyn.desktop.sessionOrder.manual',
  'exelyn.desktop.showAllProfiles',
  'exelyn.desktop.sidebarAgentsGrouped.allProfiles',
  'exelyn.desktop.sidebarCardRows',
  'exelyn.desktop.sidebarGrouping',
  'exelyn.desktop.sidebarGrouping.allProfiles',
  'exelyn.desktop.sidebarHideMessaging',
  'exelyn.desktop.sidebarRowMeta',
  'exelyn.desktop.sidebarShowAllSessions',
  'exelyn.desktop.sidebarShowArchived',
  'exelyn.desktop.sidebarSortKey',
  // Status bar.
  'exelyn.desktop.statusbarHidden.v2',
  'exelyn.desktop.statusbarOrder.v1',
  'exelyn.desktop.statusbarVisible.v2',
  // Transcript and tools.
  'exelyn.desktop.hideThreadTimeline',
  'exelyn.desktop.reasoning.collapsedByDefault',
  'exelyn.desktop.toolView.hideCodeDiffs',
  'exelyn.desktop.toolView.technical',
  // Shell, panes and behaviour.
  'exelyn.desktop.alwaysExternalLinks.v1',
  'exelyn.desktop.capabilities.catalogCardView',
  'exelyn.desktop.composerPopout.enabled',
  'exelyn.desktop.composerPopout.gesturesEnabled',
  'exelyn.desktop.files.showIgnored',
  'exelyn.desktop.keybinds',
  'exelyn.desktop.layoutPresets.v2',
  'exelyn.desktop.panesFlipped',
  'exelyn.desktop.tabStripDefault',
  'exelyn.desktop.titlebarAppActions',
  // Guidance: what the user already skipped, saw or dismissed does not come
  // back in every new browser or origin (#145600).
  'exelyn-onboarding-skipped-v1',
  'exelyn.desktop.guidance.v1',
  'exelyn.desktop.tips.last.v1',
  'exelyn.desktop.tips.next.v1',
  'exelyn.desktop.tips.retired.v1',
  'exelyn.desktop.tips.rotation.v1',
  'exelyn.desktop.tips.shownAt.v1',
  'exelyn.desktop.tours.v1',
  // Sound and media.
  'exelyn.desktop.autoSpeakReplies',
  'exelyn.desktop.completionSoundVariantId',
  'exelyn.desktop.hapticsMuted',
  'exelyn.desktop.videoPlaybackSpeed',
  // Model picker.
  'exelyn.desktop.collapsed-providers',
  'exelyn.desktop.favorite-models',
  // visible-models is a diff against known-models: they only make sense together.
  'exelyn.desktop.known-models',
  'exelyn.desktop.model-presets',
  'exelyn.desktop.visible-models'
])

/** Families whose scope rides in the key suffix (gateway aliases/order/collapsed). */
const SHARED_PREFIXES: readonly string[] = ['exelyn.desktop.sidebar.gatewayGroups.v1.']

export function isSharedPreferenceKey(key: string): boolean {
  return SHARED_KEYS.has(key) || SHARED_PREFIXES.some(prefix => key.startsWith(prefix))
}
