// A step that asks for permission: what will be read or shared on the left, and on the right what is already
// allowed, what is asked now and what has not been asked yet.
import { h, page } from './ui.js'
import { icon } from './icons.js'
const WORD = { open: 'Allowed', now: 'Asked now', later: 'Not asked yet' }, MARK = { open: 'done', now: 'target', later: 'lock' }
export const gate = (state, title, body, { word = WORD[state], glyph = MARK[state] } = {}) => h('section.gate', { class: `is-${state}` }, h('span.gate-mark', icon(glyph, 16)), h('div.gate-body', h('h2', title, h('span.sr', `, ${word}`)), body))
// The steps of one task. `at` is the one on the screen.
export const steps = (label, names, at) => h('ol.steps', { 'aria-label': label }, names.map((name, index) => h('li', { 'aria-current': index === at ? 'step' : null, class: index < at && 'is-done' }, h('b', index < at ? icon('check', 12) : String(index + 1)), h('span', name))))
export const step = (head, main, side) => page({ ...head, kind: 'is-step' }, h('div.step', h('div.step-main', main), h('aside.step-side', { 'aria-label': 'Permissions' }, h('div.card.gates', side))))
// A program names itself. The two known names are shown as people know them, any other name as it came.
const KNOWN = { 'claude-code': 'Claude Code', 'codex-mcp-client': 'Codex' }
export const reader = run => run.client ? KNOWN[run.client.name] ?? run.client.name : AGENTS[run.agent]
export const RETURN = () => gate('later', 'Allow one result back', h('p', 'A separate choice. It starts off.'))
export const AGENTS = { claude: 'Claude Code', codex: 'Codex', other: 'Your agent' }
export const configured = agent => agent?.added == null ? Boolean(agent?.seen && agent.found == null) : agent.added && !agent.off && agent.command_matches !== false
export const ready = agent => configured(agent) && agent.signed_in !== false
// A known name only if that program is the one that reads. The run itself shows any other name.
export const called = run => run.client?.matches === false ? 'Your agent' : AGENTS[run.agent]
