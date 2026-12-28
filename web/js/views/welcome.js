import { h, go, link, icon, page, card } from '../ui.js'
import { need, store } from '../state.js'
import { prepare } from '../api.js'

export const section = 'home'
export const title = () => 'Welcome'
export const load = async () => { await need('library', 'projects'); return {} }
// Leaving this page in any way marks it as seen. Home then shows its own empty state, also before the mark is saved.
export let left = false
export const leave = () => { left = true; if (store.state?.welcome) { store.state.welcome = false; prepare('/settings', { welcome: false }).catch(() => {}) } }
export const render = () => {
  const start = (glyph, name, text, href, action) => h('li.start', h('span.empty-mark', icon(glyph, 20)), h('h2', name), h('p', text), go(action, href, { kind: 'main' }))
  const fact = (glyph, title, text) => h('li.line', h('span.line-mark', icon(glyph)), h('span.line-main', h('span', title), h('small', text)))
  return page({ title: 'What is worth building next?', note: 'NeedHound follows real problems to the gap that nobody has filled.', kind: 'is-narrow' },
    card('Start with one of these', { more: link('See an example', '/example') }, h('ul.starts', start('folder', 'Improve a project', 'Start from a folder or a public GitHub repository.', '/add', 'Improve a project'), start('discover', 'Find something new', 'Get local proposals from public reports. No project or agent required.', '/discover', 'Find something new'))),
    card('Good to know', {}, h('ul.lines.is-tall', fact('lock', 'Nothing has been read or sent', 'You approve each read and each text first.'), fact('folder', 'Your library stays here', 'NeedHound has no server and no account.'),
      h('li.line', h('span.line-mark', icon('agent')), h('span.line-main', h('span', 'Go deeper with your own agent'), h('small', link('Connect Claude Code or Codex', '/settings/agents'), ' for project ideas or an optional review of public reports.'))))))
}
