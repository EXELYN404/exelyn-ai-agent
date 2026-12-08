import { Box, Text, useStdout } from '@exelyn/ink'
import { useStore } from '@nanostores/react'

import { useAgentRoster } from '../app/agentRoster.js'
import { $uiState } from '../app/uiStore.js'
import { compactPreview } from '../lib/text.js'

const CATS = [
  { role: 'Lead', breed: 'Tuxedo', color: 'primary' },
  { role: 'Architect', breed: 'Siamese', color: 'accent' },
  { role: 'Frontend', breed: 'Calico', color: 'prompt' },
  { role: 'Backend', breed: 'Russian Blue', color: 'ok' },
  { role: 'Researcher', breed: 'Ginger Tabby', color: 'warn' },
  { role: 'QA', breed: 'Void', color: 'statusBad' }
] as const

/** Always-visible roster for the cat swarm. The panel is presentation only:
 * swarm execution keeps its existing CLI/Web surfaces, while this pane makes
 * the six roles visible next to the chat at all times. */
export function MultiAgentPanel({ cols }: { cols: number }) {
  const { theme: t } = useStore($uiState)
  const roster = useAgentRoster()
  const { stdout } = useStdout()
  const active = roster.filter(agent => agent.status === 'running' || agent.status === 'queued').length
  const rows = Math.max(0, (stdout?.rows ?? 30) - 14)

  return (
    <Box
      borderColor={t.color.border}
      borderStyle="round"
      flexDirection="column"
      flexShrink={0}
      marginRight={1}
      paddingX={1}
      width={cols}
    >
      <Text bold color={t.color.accent}>
        MULTI AGENT
      </Text>
      <Text color={t.color.muted}>{active ? `${active} active` : 'no active swarm'}</Text>
      <Box flexDirection="column" marginTop={1}>
        {CATS.map(cat => (
          <Box flexDirection="column" key={cat.role}>
            <Text wrap="truncate-end">
              <Text color={t.color[cat.color]}>● </Text>
              <Text color={active ? t.color.text : t.color.muted}>{cat.role}</Text>
            </Text>
            <Text color={t.color.muted} wrap="truncate-end">
              {`  ${cat.breed}`}
            </Text>
          </Box>
        ))}
      </Box>
      {active ? (
        <Box flexDirection="column" marginTop={1}>
          <Text bold color={t.color.accent}>
            LIVE
          </Text>
          {roster
            .filter(agent => agent.status === 'running' || agent.status === 'queued')
            .slice(0, Math.max(0, rows))
            .map(agent => (
              <Text color={t.color.muted} key={agent.id} wrap="truncate-end">
                {`↳ ${compactPreview(agent.goal, cols - 4)}`}
              </Text>
            ))}
        </Box>
      ) : (
        <Box marginTop={1}>
          <Text color={t.color.muted} wrap="truncate-end">
            /swarm to launch
          </Text>
        </Box>
      )}
    </Box>
  )
}
