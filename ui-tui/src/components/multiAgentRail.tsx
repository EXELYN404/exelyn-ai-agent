import { Box, Text, useStdout } from '@exelyn/ink'
import { useStore } from '@nanostores/react'

import { useAgentRoster } from '../app/agentRoster.js'
import { $uiState } from '../app/uiStore.js'
import type { Theme } from '../theme.js'

import { LiveAgentsPanel } from './agentsPanel.js'

const RAIL_WIDTH = 26
const MIN_COLUMNS = 96

/** Persistent left rail for the multi-agent surface. The full audit view stays on `/agents`. */
export function MultiAgentRail({ t }: { t: Theme }) {
  const { stdout } = useStdout()
  const ui = useStore($uiState)
  const agents = useAgentRoster()

  if ((stdout?.columns ?? 0) < MIN_COLUMNS) {
    return null
  }

  const running = agents.filter(agent => agent.status === 'running' || agent.status === 'queued').length

  return (
    <Box
      borderColor={t.color.border}
      borderStyle="round"
      flexDirection="column"
      flexShrink={0}
      justifyContent="space-between"
      marginRight={1}
      paddingX={1}
      paddingY={1}
      width={RAIL_WIDTH}
    >
      <Box flexDirection="column">
        <Text bold color={t.color.accent}>
          MULTI AGENT
        </Text>
        <Text color={t.color.muted}>
          {running ? `${running} active` : 'idle'} · {ui.liveSessionCount} sessions
        </Text>
        <Text color={t.color.border}>──────────────────</Text>
        <LiveAgentsPanel cols={RAIL_WIDTH - 4} />
      </Box>
      <Box flexDirection="column">
        <Text color={t.color.border}>──────────────────</Text>
        <Text color={t.color.muted}>/agents audit</Text>
        <Text color={t.color.muted}>/model switch</Text>
      </Box>
    </Box>
  )
}
