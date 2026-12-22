import { h, go, link, icon } from '../ui.js'
import { need, store } from '../state.js'
import { prepare } from '../api.js'
import { river } from './home.js'

export const section = 'home'
export const title = () => 'Welcome'
export const load = async () => { await need('library', 'projects'); return {} }
// Leaving this page in any way marks it as seen. Home then shows its own empty state, also before the mark is saved.
export let left = false
export const leave = () => { left = true; if (store.state?.welcome) { store.state.welcome = false; prepare('/settings', { welcome: false }).catch(() => {}) } }
export const render = () => {
  const way = (tone, glyph, name, text, href) => h('li', { class: tone }, h('a.way-in', { href, 'data-keep': href }, h('span.way-mark', icon(glyph, 26)), h('span', h('span.way-name', name), h('span.soft', text)), h('span.way-line', { 'aria-hidden': 'true' })), h('span.stones', { 'aria-hidden': 'true' }))
  const fact = (glyph, title, text) => h('li', icon(glyph, 22), h('p', h('span.strong', title), ' ', h('span.soft', text)))
  return h('div.map.welcome', river(), h('div.hello', h('div.hello-near.near', h('h1', { tabindex: -1 }, 'What is worth building next?'), h('p.lead', 'NeedHound follows real problems to the gap that nobody has filled.'),
      h('ul.ways-in', way('c0', 'folder', 'Improve a project', 'Start from a folder or a public GitHub repository.', '/add'), way('cd', 'topic', 'Find something new', 'Start from problems that people report in public.', '/discover'))),
    h('div'), h('div.hello-far.far', h('p.sign.is-on', 'An idea you can defend'), h('ul.stack', ['Who has the problem', 'The evidence, in their own words', 'The closest tool that exists', 'The gap that remains'].map(text => h('li', text))), h('p', link('See an example', '/example')))),
  h('ul.promises', fact('lock', 'Nothing has been read or sent.', 'You approve each read and each text first.'), fact('folder', 'Your library stays here.', 'NeedHound has no server and no account.'), h('li', icon('terminal', 22), h('p', h('span.strong', 'Your own agent does the thinking.'), ' ', link('Connect Claude Code or Codex', '/settings/agents'), h('span.soft', ' now or later.')))))
}
