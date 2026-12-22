import { h, put, button, go, page, card, empty, tabs, select, time, redraw } from '../ui.js'
import { need, refresh, store } from '../state.js'
import { idea, waits, newest } from '../model.js'
import { ideaRows, rowsHead } from '../rows.js'
import { count, day, number } from '../format.js'
import { origin, from } from '../draft.js'

export const section = 'ideas'
const TABS = {
  decide: { name: 'To decide', path: '/ideas', has: waits, none: ['ideas', 'Nothing to decide', 'New ideas appear here after your agent looks at a project or at public reports.'] },
  saved: { name: 'Saved', has: item => item.decision === 'saved', when: item => item.decided, none: ['bookmark', 'Nothing saved yet', 'Save an idea to keep it here until you build it or dismiss it.'] },
  dismissed: { name: 'Dismissed', has: item => item.decision === 'dismissed', when: item => item.decided, none: ['dismiss', 'Nothing dismissed', 'Ideas you dismiss wait here. You can restore them at any time.'] },
  implemented: { name: 'Implemented', has: item => item.decision === 'implemented', when: item => item.decided, none: ['built', 'Nothing implemented yet', 'Mark an idea as implemented when you have built it. It then moves here.'] },
  resolved: { name: 'Resolved', has: item => item.resolved, when: item => item.checks[0].checked, none: ['done', 'No gap was closed', 'When another tool closes a gap, open the idea and mark the gap as closed. The idea then moves here, and your decision stays the same.'] }
}
const pathOf = tab => TABS[tab].path ?? `/library/${tab}`
const TYPES = [['', 'All types'], ['feature', 'Features'], ['improvement', 'Improvements'], ['technology', 'Technologies'], ['new', 'New projects']]
const SOURCES = [['', 'All sources'], ['projects', 'My projects'], ['reports', 'Public reports']]
const SORTS = [['', 'Newest first'], ['oldest', 'Oldest first'], ['title', 'Title, A to Z']]

export const title = data => data.tab === 'decide' ? 'Ideas' : `${TABS[data.tab].name} ideas`
export const load = async ({ params }) => {
  const tab = params.tab ?? 'decide'
  if (!Object.hasOwn(TABS, tab)) throw Object.assign(new Error(), { status: 404, what: '' })
  await need('library', 'projects')
  return { tab }
}
export const render = ({ tab }, ctx) => {
  const root = h('div.fill'), here = TABS[tab], when = here.when ?? (item => item.updated)
  const every = () => store.library.ideas.map(raw => idea(raw, store.library.projects))
  const picked = { project: ctx.query.get('project') ?? '', type: ctx.query.get('type') ?? '', source: ctx.query.get('source') ?? '', sort: ctx.query.get('sort') ?? '' }
  const search = more => { const all = new URLSearchParams(Object.entries({ ...picked, ...more }).filter(([, value]) => value)); return all.size ? `?${all}` : '' }
  const filter = more => ctx.go(pathOf(tab) + search(more), { replace: true, hold: true })
  const fits = item => (!picked.project || item.from.id === picked.project) && (!picked.type || item.type === picked.type) && (!picked.source || (item.kind === 'discover') === (picked.source === 'reports'))
  const order = picked.sort === 'title' ? (a, b) => a.title.localeCompare(b.title) : picked.sort === 'oldest' ? (a, b) => newest(when)(b, a) : newest(when)
  const mine = every().filter(here.has), items = mine.filter(fits).sort(order), filtered = Boolean(picked.project || picked.type || picked.source)
  from(tab === 'decide' ? 'Ideas' : here.name, pathOf(tab) + search(), items)

  const known = new Set(items.map(item => item.id))
  let left = items.length, fresh = 0
  const total = h('p.total', { role: 'status' }), acts = h('div.slot'), places = h('div.slot')
  const say = () => { total.textContent = filtered ? `${number(left)} of ${count(mine.length, 'idea')}` : count(left, 'idea') }
  const list = items.length ? ideaRows({ items, current: origin.last, label: `${here.name}, ${count(items.length, 'idea')}`, leaves: item => !here.has(item), date: here.when ? item => when(item) ? time(when(item), day) : 'Not recorded' : undefined, missing: tab === 'resolved' ? item => item.resolved ? `Closed by ${item.checks[0].source}` : item.gapLine : undefined,
    // An idea can stand on two tabs, because closing its gap never changes the decision.
    also: item => tab === 'resolved' ? { saved: 'also saved', dismissed: 'also dismissed', implemented: 'also implemented' }[item.decision] : item.resolved && here.when && 'also resolved',
    onchange: ({ current, items: now }) => { origin.last = current?.id; left = now.filter(here.has).length; say(); draw() } }) : null
  const choices = [['', 'All projects'], ...store.library.projects.map(one => [String(one.id), one.name])]
  const bar = h('div.toolbar', select('Project', choices, picked.project, project => filter({ project, source: project ? '' : picked.source })), select('Type', TYPES, picked.type, type => filter({ type })), select('Source', SOURCES, picked.source, source => filter({ source, project: source === 'reports' ? '' : picked.project })),
    filtered && button('Clear filters', () => filter({ project: '', type: '', source: '' }), { kind: 'quiet', glyph: 'close' }), h('div.push', total, select('Sort', SORTS, picked.sort, sort => filter({ sort }))))
  const keys = h('p.keys-line', [['↑ ↓', 'Move'], ['Enter', 'Open'], ...(tab === 'decide' || tab === 'saved' ? [['S', tab === 'saved' ? 'Remove' : 'Save'], ['D', 'Dismiss'], ['I', 'Implemented']] : []), ['Z', 'Undo']].map(([names, text]) => h('span', names.split(' ').map(name => h('kbd', name)), text)))
  const body = items.length ? h('section.card.is-list', { 'aria-label': here.name }, rowsHead({ missing: tab === 'resolved' ? 'What closed the gap' : undefined, date: here.when ? here.name : undefined }), list, h('footer.card-foot', keys))
    : h('section.card', filtered && mine.length ? empty('filter', 'No idea matches these filters', `${count(mine.length, 'idea')} ${mine.length === 1 ? 'is' : 'are'} in this list without them.`, button('Clear filters', () => filter({ project: '', type: '', source: '' }), { kind: 'main', keep: 'clear' }))
      : empty(...here.none, ...(tab === 'decide' ? [go('Add a project', '/add', { kind: 'main' }), go('Search public reports', '/discover')] : [go('Ideas to decide', '/ideas', { kind: 'main' })])))
  // The list stays as it is. Only the numbers on the tabs and the button for new results are drawn again.
  const draw = () => {
    const all = every()
    redraw(acts, fresh > 0 && button(`Show ${count(fresh, 'update')}`, () => ctx.reload(), { glyph: 'again', kind: 'main', keep: 'updates' }), store.library.pending.length > 0 && go(`Compare ${count(store.library.pending.length, 'new result')}`, '/updates', { glyph: 'compare' }), go('Search public reports', '/discover', { glyph: 'discover' }))
    put(places, tabs('Ideas', Object.entries(TABS).map(([key, one]) => [pathOf(key), one.name, all.filter(one.has).length]), pathOf(tab)))
  }
  ctx.changed = async () => {
    await refresh('library')
    if (!ctx.active()) return
    list?.sync()
    fresh = every().filter(item => here.has(item) && fits(item) && !known.has(item.id)).length
    draw()
  }
  if (ctx.back && origin.last) ctx.focus = () => list?.focusCurrent()
  say(); draw()
  return put(root, page({ title: 'Ideas', acts, tabs: places }, bar, body))
}
