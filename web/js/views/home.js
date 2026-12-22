import { h, put, button, go, link, tabs, icon, badge, act } from '../ui.js'
import { need, refresh, store } from '../state.js'
import { idea, open } from '../model.js'
import { ideaRows, gone } from '../rows.js'
import { count, number, at } from '../format.js'
import { from } from '../draft.js'
import { TABS } from './library.js'

export const section = 'home'
export const title = () => 'Home'
const STEPS = 8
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
  from('Home', filter ? `/?for=${filter}` : '/', items)
  const compare = total => [icon('idea'), total ? `${count(total, 'new result')} to compare with your ideas` : 'Every new result is compared', icon('right', 18)]
  const compared = waiting ? h('a', { href: '/updates', 'data-keep': 'updates-strip' }, compare(waiting)) : null
  const strip = (waiting || pending.length) ? h('div.review-strip',
    compared,
    pending.length ? h('a', { href: pending.length === 1 ? `/schedule/${pending[0].kind}/${encodeURIComponent(pending[0].target)}` : '/schedule' }, icon('clock'), `${count(pending.length, 'scheduled read')} to review`, icon('right', 18)) : null) : null

  if (!all.length) {
    const linked = projects.length, decided = ideas.length
    root.classList.add('home-wide')
    let parts
    if (decided) {
      parts = { near: [h('h1', 'You decided on every idea'), h('p.lead', 'New ideas appear here after your agent looks at a project or at public reports.'), starts()],
        far: [h('p.sign.is-off', 'Nothing left to decide'), h('ul.after.next-steps', Object.entries(TABS).map(([key, tab]) => h('li', h('div', link(tab.name, `/library/${key}`)), h('span.nums.strong', number(ideas.filter(tab.has).length)))))] }
    } else if (linked) {
      parts = { near: [h('h1', 'No ideas yet'), h('p.lead', 'Your projects are linked. Choose what your agent may read to get the first ideas.'),
        h('ul.next-steps', projects.slice(0, STEPS).map(project => {
          const off = project.state === 'disconnected', lost = project.state === 'not_found'
          return h('li', badge({ mark: project.mark, off }), h('div', h('p.strong', project.name), h('p.small.faint', off ? 'Disconnected' : lost ? 'The folder was not found' : project.last_read ? `Read ${at(project.last_read)}` : 'Not read yet')),
            off || lost ? go('Open', `/projects/${project.id}`, { 'aria-label': `Open ${project.name}`, keep: `get-${project.id}` }) : go('Get ideas', `/projects/${project.id}?next=read`, { 'aria-label': `Get ideas for ${project.name}`, keep: `get-${project.id}` }))
        })), linked > STEPS && h('p', link(`All ${linked} projects`, '/projects'))],
        far: [h('p.sign.is-off', 'Ideas appear here'), h('p.soft', 'Each one shows who has the problem, the evidence and what is still missing.'), h('p', link('See an example', '/example'))] }
    } else {
      parts = { near: [h('h1', 'Where should NeedHound look?'), h('p.lead', 'Link a project you already have, or search public reports for a new one. You approve every read first.'), starts()],
        far: [h('p.sign.is-off', 'Ideas appear here'), h('p.soft', 'Each one shows who has the problem, the evidence and what is still missing.'), h('p', link('See an example', '/example'))] }
    }
    // There are no rows here that could move under the reader.
    ctx.changed = async () => {
      const known = JSON.stringify([store.library, store.projects, store.schedule.targets])
      await refresh('library', 'projects', 'schedule')
      if (ctx.active() && JSON.stringify([store.library, store.projects, store.schedule.targets]) !== known) ctx.reload({ hold: true })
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
  const known = new Set(items.map(item => item.id)), compares = new Set(store.library.pending.map(one => one.snapshot)), plans = new Set(pending.map(target => target.target))
  ctx.changed = async () => {
    await refresh('library', 'schedule')
    if (!ctx.active()) return
    list?.sync(); filters()
    const left = store.library.pending
    if (compared) put(compared, compare(left.length))
    const extra = open(store.library.ideas.map(raw => idea(raw, store.library.projects))).filter(item => (FILTERS[filter] ?? FILTERS[''])(item) && !known.has(item.id)).length + left.filter(one => !compares.has(one.snapshot)).length + store.schedule.targets.filter(one => one.schedule.pending && !plans.has(one.target)).length
    if (extra) put(news, button(`Show ${count(extra, 'update')}`, () => ctx.reload(), { glyph: 'again', kind: 'main', keep: 'updates' }))
  }
  if (ctx.back && last) ctx.focus = () => list?.focusCurrent()

  const head = h('div.cols.map-head', h('p', 'What was reported'), h('p', 'The gap'), heading)
  const none = h('div.blank', h('div'), h('div'), h('div.blank-far.far', h('p.sign.is-off', filter === 'new' ? 'No new project ideas' : 'No ideas for your projects'), h('p.soft', filter === 'new' ? 'Search public reports to find an unmet need.' : 'Link a project and choose what your agent may read.'), h('p.after', filter === 'new' ? go('Search public reports', '/discover') : go('Add a project', '/add'))))
  return put(root, river(), bar, strip, head, list ?? none, h('div.map-foot', h('span.key.guide', h('span.node'), 'Public report'), h('span.key.guide', h('span.node.is-file'), 'Note from your files'), h('span.key.guide', h('span.stones', { 'aria-hidden': 'true' }), 'Proposed, not built'), list && h('div.push', keys([['↑ ↓', 'Move'], ['Enter', 'Open'], ['S', 'Save'], ['D', 'Dismiss'], ['I', 'Implemented'], ['Z', 'Undo']]))))
}
