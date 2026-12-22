import { h, put, button, go, link, tabs, icon, badge, act } from '../ui.js'
import { need, refresh, store } from '../state.js'
import { idea, open } from '../model.js'
import { ideaRows, gone } from '../rows.js'
import { count, at } from '../format.js'
import { origin } from '../draft.js'

export const section = 'home'
export const title = () => 'Home'
const FILTERS = { '': () => true, projects: item => item.kind === 'project', new: item => item.kind === 'discover' }
let last = null
export const remember = id => { last = id }

export const load = async () => { await need('library', 'projects', 'schedule'); return { ideas: store.library.ideas.map(raw => idea(raw, store.library.projects)) } }

export const river = () => h('div.river', { 'aria-hidden': 'true' })
const keys = pairs => pairs.map(([key, text]) => h('span.key', key.split(' ').map(one => h('kbd', one)), text))

const starts = () => h('div.row-btns', go('Add a project', '/add', { kind: 'main' }), go('Search public reports', '/discover', { kind: 'main' }))
const blank = ({ near, water, far }) => h('div.blank', h('div.blank-near.near', near), h('div.blank-water.water', water), h('div.blank-far.far', far))

export const render = ({ ideas }, ctx) => {
  const filter = ctx.query.get('for') ?? '', all = open(ideas), items = all.filter(FILTERS[filter] ?? FILTERS['']), projects = store.projects, pending = store.schedule.targets.filter(target => target.schedule.pending), waiting = store.library.pending.length
  const root = h('div.map.home')
  Object.assign(origin, { name: 'Home', href: filter ? `/?for=${filter}` : '/' })
  const strip = (waiting || pending.length) ? h('div.review-strip',
    waiting ? h('a', { href: '/updates' }, icon('idea'), `${count(waiting, 'new result')} to compare with your ideas`, icon('right', 18)) : null,
    pending.length ? h('a', { href: pending.length === 1 ? `/schedule/${pending[0].kind}/${encodeURIComponent(pending[0].target)}` : '/schedule' }, icon('clock'), `${count(pending.length, 'scheduled read')} to review`, icon('right', 18)) : null) : null

  if (!all.length) {
    const linked = projects.length, decided = ideas.length
    root.classList.add('home-wide')
    let parts
    if (decided) {
      const total = state => ideas.filter(item => state === 'resolved' ? item.resolved : item.decision === state && !(state === 'saved' && item.resolved)).length
      parts = { near: [h('h1', 'You decided on every idea'), h('p.lead', 'New ideas appear here after your agent looks at a project or at public reports.'), starts()],
        far: [h('p.sign.is-off', 'Nothing left to decide'), h('ul.after.next-steps', [['saved', 'Saved'], ['dismissed', 'Dismissed'], ['implemented', 'Implemented'], ['resolved', 'Resolved']].map(([key, name]) => h('li', h('div', link(name, `/library/${key}`)), h('span.nums.strong', String(total(key))))))] }
    } else if (linked) {
      parts = { near: [h('h1', 'No ideas yet'), h('p.lead', 'Your projects are linked. Choose what your agent may read to get the first ideas.'),
        h('ul.next-steps', projects.slice(0, 8).map(project => h('li', badge(project), h('div', h('p.strong', project.name), h('p.small.faint', project.last_read ? `Read ${at(project.last_read)}` : 'Not read yet')), go('Get ideas', `/projects/${project.id}?next=read`, { keep: `get-${project.id}` }))))],
        far: [h('p.sign.is-off', 'Ideas appear here'), h('p.soft', 'Each one shows who has the problem, the evidence and what is still missing.'), h('p', link('See an example', '/example'))] }
    } else {
      parts = { near: [h('h1', 'Where should NeedHound look?'), h('p.lead', 'Link a project you already have, or search public reports for a new one. You approve every read first.'), starts()],
        far: [h('p.sign.is-off', 'Ideas appear here'), h('p.soft', 'Each one shows who has the problem, the evidence and what is still missing.'), h('p', link('See an example', '/example'))] }
    }
    return put(root, river(), strip, blank(parts))
  }

  const heading = h('h1'), total = () => { const rest = rows ? rows.count : items.length; put(heading, count(rest, 'idea')) }
  let rows = null
  const list = items.length ? ideaRows({ items, current: last, onchange: ({ current, items: now }) => { last = current?.id; rows.count = now.filter(item => !gone(item)).length; total(); filters() } }) : null
  if (list) { rows = list; rows.count = items.length }
  total()
  const news = h('div.push'), bar = h('div.map-bar')
  const filters = () => { const now = open(store.library.ideas.map(raw => idea(raw, store.library.projects))); put(bar, tabs('Show', [['/', 'All ideas', now.length], ['/?for=projects', 'For my projects', now.filter(FILTERS.projects).length], ['/?for=new', 'New projects', now.filter(FILTERS.new).length]], filter ? `/?for=${filter}` : '/'), news) }
  filters()
  put(news, go('Add a project', '/add', { glyph: 'plus', kind: 'quiet', title: 'Add a project' }), go('Search public reports', '/discover', { glyph: 'topic', kind: 'quiet', title: 'Search public reports' }))
  // New data never moves the rows. The user asks for it.
  const known = new Set(ideas.map(item => `${item.id}:${item.revision}`)), waitingBefore = waiting
  ctx.changed = async () => {
    await refresh('library', 'schedule')
    const extra = store.library.ideas.filter(raw => !known.has(`${raw.id}:${raw.revision}`)).length + Math.max(0, store.library.pending.length - waitingBefore)
    if (extra) put(news, button(`Show ${count(extra, 'update')}`, () => ctx.reload(), { glyph: 'again', kind: 'main', keep: 'updates' }))
  }
  if (ctx.back && last) ctx.focus = () => list?.focusCurrent()

  const head = h('div.cols.map-head', h('p', 'What was reported'), h('p', 'The gap'), heading)
  const none = h('div.blank', h('div'), h('div'), h('div.blank-far.far', h('p.sign.is-off', filter === 'new' ? 'No new project ideas' : 'No ideas for your projects'), h('p.soft', filter === 'new' ? 'Search public reports to find an unmet need.' : 'Link a project and choose what your agent may read.'), h('p.after', filter === 'new' ? go('Search public reports', '/discover') : go('Add a project', '/add'))))
  return put(root, river(), bar, strip, head, list ?? none, h('div.map-foot', h('span.key.guide', h('span.node'), 'Public report'), h('span.key.guide', h('span.node.is-file'), 'Note from your files'), h('span.key.guide', h('span.stones', { 'aria-hidden': 'true' }), 'Proposed, not built'), list && h('div.push', keys([['↑ ↓', 'Move'], ['Enter', 'Open'], ['S', 'Save'], ['D', 'Dismiss'], ['I', 'Implemented'], ['Z', 'Undo']]))))
}
