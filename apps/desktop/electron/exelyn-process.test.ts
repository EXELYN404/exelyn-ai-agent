import { describe, expect, it } from 'vitest'

import { commandLineIsEXELYNRuntime } from './exelyn-process'

// HX003: process identity comes from a whole argv TOKEN, never an argv substring.
describe('commandLineIsEXELYNRuntime (HX003 token matching)', () => {
  it('matches a real EXELYN gateway command line', () => {
    expect(commandLineIsEXELYNRuntime('exelyn\0gateway\0run')).toBe(true)
    expect(commandLineIsEXELYNRuntime('exelyn gateway run')).toBe(true)
    expect(commandLineIsEXELYNRuntime('exelyn --profile work gateway run')).toBe(true)
  })

  it('matches a EXELYN launched by an interpreter (basename of a path token)', () => {
    expect(commandLineIsEXELYNRuntime('/venv/bin/python\0/venv/bin/exelyn\0gateway\0run')).toBe(true)
    expect(commandLineIsEXELYNRuntime('C:\\EXELYN\\exelyn.exe gateway run')).toBe(true)
  })

  // The bug this replaces: a bare `.includes('exelyn')` matched any of these.
  it('does NOT match an unrelated process whose path merely contains "exelyn"', () => {
    expect(commandLineIsEXELYNRuntime('vim /home/user/exelyn-notes.txt')).toBe(false)
    expect(commandLineIsEXELYNRuntime('/opt/exelynbrew/bin/tool --run')).toBe(false)
    expect(commandLineIsEXELYNRuntime('node /srv/exelyn-dashboard/server.js')).toBe(false)
    expect(commandLineIsEXELYNRuntime('cat ~/.exelyn/config.yaml')).toBe(false)
  })

  // G2 (#150283): the real unmanaged-gateway launch is `python -m exelyn_cli.main … gateway
  // run`, which the executable-basename-only matcher REJECTED — so findRunningGatewayProfiles
  // missed a live gateway at first launch / profile repair. Mirror the canonical Python matcher
  // (gateway.status.looks_like_gateway_command_line): recognize the module entry point, by argv
  // TOKENS not a substring, carrying the gateway subcommand.
  it('matches a module-launched gateway (python -m exelyn_cli.main … gateway run)', () => {
    expect(commandLineIsEXELYNRuntime('python\0-m\0exelyn_cli.main\0-p\0x\0gateway\0run')).toBe(true)
    expect(commandLineIsEXELYNRuntime('python -m exelyn_cli.main -p x gateway run')).toBe(true)
    expect(commandLineIsEXELYNRuntime('/venv/bin/python /venv/lib/exelyn_cli/main.py gateway run')).toBe(true)
    expect(commandLineIsEXELYNRuntime('python -m exelyn_cli.main --profile work gateway run')).toBe(true)
  })

  it('does NOT match a module entry without the gateway subcommand, nor an unrelated exelyn-tool path', () => {
    // A exelyn_cli.main invocation that is not a gateway (e.g. `chat`) is not a running gateway.
    expect(commandLineIsEXELYNRuntime('python -m exelyn_cli.main chat')).toBe(false)
    // HX003: no substring; an unrelated tool whose path contains "exelyn" is never a runtime.
    expect(commandLineIsEXELYNRuntime('/opt/exelyn-tool/foo gateway run')).toBe(false)
    // `-p gateway` is a profile value, not a subcommand.
    expect(commandLineIsEXELYNRuntime('python -m exelyn_cli.main -p gateway chat')).toBe(false)
  })
})
