// The sidebar: places, projects, the agent and settings. It is the same on every screen.
import { h, put, icon, badge, time, MAC } from './ui.js'
import { hound } from './icons.js'
import { store, refresh } from './state.js'
import { tally } from './model.js'
import { AGENTS, called } from './gates.js'
import { left, now, count, number, at } from './format.js'

const root = document.getElementById('top'), page = document.documentElement, KEY = 'needhound-sidebar'
// In a narrow window the sidebar starts as icons, and opens over the page.
const narrow = matchMedia('(max-width: 1119px)')
const kept = () => { try { return localStorage.getItem(KEY) } catch { return null } }
let over = false, wide = kept() !== 'icons', here = {}, openSearch = () => {}
const state = () => narrow.matches ? over ? 'over' : 'icons' : wide ? 'wide' : 'icons'
const apply = () => { page.dataset.side = state() }
export const fold = () => { if (!over) return false; over = false; draw(); return true }
const toggle = () => {
  if (narrow.matches) over = !over
  else { wide = !wide; try { localStorage.setItem(KEY, wide ? 'wide' : 'icons') } catch {} }
  draw()
}
narrow.addEventListener('change', () => { over = false; draw() })
document.addEventListener('click', event => { if (over && !root.contains(event.target)) fold() })

const many = (total, words) => total > 0 && [h('span.count', { 'aria-hidden': 'true' }, number(total)), h('span.sr', `, ${words}`)]
const agent = tip => {
  const run = store.state?.run && !store.state.run.ended && store.state.run
  if (run) return h('a.side-agent.is-live', { href: `/runs/${run.id}`, 'data-keep': 'top-run', title: tip && 'Open the run' }, h('span.side-mark', icon('agent', 18), h('i')), h('span.side-text', h('span.clip', run.state === 'working' ? `${called(run)} is working` : `Waiting for ${called(run).replace('Your', 'your')}`), h('small', h('span.clip', run.target.name), h('span.nums', { 'data-until': run.expires, 'aria-label': 'Time left' }, left(run.expires - now())))))
  const all = store.agents ?? [], known = all.filter(one => one.added).sort((a, b) => (b.seen?.at ?? 0) - (a.seen?.at ?? 0))[0]
  return h('a.side-agent', { href: '/settings/agents', class: known && 'is-on', 'data-keep': 'top-agent', title: tip && (known ? `${AGENTS[known.agent]}, connected` : 'Connect an agent') }, h('span.side-mark', icon('agent', 18), known && h('i')),
    h('span.side-text', h('span.clip', known ? AGENTS[known.agent] : store.agents ? 'No agent connected' : 'Agent'), h('small.clip', known ? known.seen ? ['Seen ', time(known.seen.at, at)] : 'Connected, not seen yet' : store.agents ? 'Connect Claude Code or Codex' : 'Not checked')))
}

export const draw = (next = {}) => {
  Object.assign(here, next); if (next.search) openSearch = next.search
  apply()
  if (!store.state) return
  const { section, place } = here, { counts, runner } = store.state, found = store.library && tally(store.library.ideas), slim = state() === 'icons'
  const focused = root.contains(document.activeElement) && document.activeElement.dataset.keep, scrolled = root.querySelector('.side-projects')?.scrollTop
  const item = (name, href, key, glyph, extra) => h('li', h('a.tab', { href, 'aria-current': section === key ? 'page' : null, 'data-keep': `top-${key}`, title: slim ? name : null }, icon(glyph, 18), h('span.side-name', name), extra))
  const linked = store.projects ?? []
  put(root,
    h('div.side-top', h('a.brand', { href: '/', 'aria-label': 'NeedHound, Home', 'data-keep': 'brand' }, h('span.brand-mark', hound(20)), h('span.side-name', 'NeedHound')),
      h('button.btn.icon.quiet.side-fold', { type: 'button', 'aria-label': slim ? 'Open the sidebar' : 'Reduce the sidebar', title: slim ? 'Open the sidebar' : 'Reduce the sidebar', 'aria-expanded': String(!slim), 'data-keep': 'side-fold', onclick: toggle }, icon('side', 18))),
    h('button.finder', { type: 'button', onclick: () => openSearch(), 'aria-keyshortcuts': 'Control+K Meta+K', 'data-keep': 'top-search', title: slim ? 'Search' : null }, icon('search', slim ? 18 : 16), h('span.side-name', 'Search'), h('kbd', { 'aria-hidden': 'true' }, MAC ? '⌘ K' : 'Ctrl K')),
    h('nav.side-nav', { 'aria-label': 'Main' }, h('ul',
      item('Home', '/', 'home', 'home', many(counts.updates, `${count(counts.updates, 'result')} to compare`)),
      item('Ideas', '/ideas', 'ideas', 'ideas', many(found ? found.decide : counts.home, 'to decide')),
      item('Discover', '/discover', 'discover', 'discover'),
      item('Schedule', '/schedule', 'schedule', 'schedule', [many(counts.pending, `${count(counts.pending, 'read')} to review`), runner.active && !counts.pending && [h('i.live', { title: 'Schedules are running' }), h('span.sr', ', running')]]),
      item('Activity', '/activity', 'activity', 'activity'))),
    h('nav.side-group', { 'aria-label': 'Projects' },
      h('div.side-head-row', h('a.side-title', { href: '/projects', 'aria-current': section === 'projects' && !place ? 'page' : null, 'data-keep': 'top-projects', title: slim ? 'All projects' : null }, slim ? icon('projects', 18) : 'Projects'), h('a.btn.icon.slim.quiet', { href: '/add', 'aria-label': 'Add a project', title: 'Add a project', 'data-keep': 'top-add' }, icon('plus'))),
      linked.length ? h('ul.side-projects', linked.map(one => { const total = found ? found.projects[one.id] ?? 0 : one.ideas ?? 0; return h('li', h('a.tab', { href: `/projects/${one.id}`, 'aria-current': section === 'projects' && place === one.id ? 'page' : null, 'data-keep': `top-${one.id}`, title: slim ? one.name : null }, badge({ mark: one.mark, off: one.state === 'disconnected' }), h('span.side-name.clip', one.name), total > 0 && [h('span.count.is-quiet', { 'aria-hidden': 'true' }, number(total)), h('span.sr', `, ${count(total, 'open idea')}`)])) }))
        : h('p.side-none', 'Link a folder or a repository to see it here.')),
    h('div.side-end', agent(slim), h('a.tab', { href: '/settings', 'aria-current': section === 'settings' ? 'page' : null, 'data-keep': 'top-settings', title: slim ? 'Settings' : null }, icon('settings', 18), h('span.side-name', 'Settings'))))
  const list = root.querySelector('.side-projects')
  if (list && scrolled != null) list.scrollTop = scrolled
  else list?.querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest' })
  if (focused) [...root.querySelectorAll('[data-keep]')].find(node => node.dataset.keep === focused)?.focus({ preventScroll: true })
}
export const away = () => { put(root); root.hidden = true; page.dataset.side = 'none' }
// The sidebar needs little, so a missing part never stops a screen.
export const fill = async () => { try { await refresh(...['library', 'agents'].filter(name => !store[name])) } catch {} draw() }
