// A gate on the border: what is already allowed, what is asked now, and what has not been asked yet.
import { h } from './ui.js'
import { gate as mark } from './icons.js'
const WORD = { open: 'Allowed', now: 'Asked now', later: 'Not asked yet' }
export const gate = (state, title, body, { back, word = WORD[state] } = {}) => h('section.gate', { class: `is-${state}` }, mark(state, back), h('h2', title, h('span.sr', `, ${word}`)), body)
export const crossing = (side, gates) => h('div.crossing', h('div.side.near', side), h('div.gates.far', gates))
export const AGENTS = { claude: 'Claude Code', codex: 'Codex', other: 'Your agent' }
