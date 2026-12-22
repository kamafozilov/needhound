import { h, put, button, go, link, icon, badge, time, page, card, empty, waiting as busy } from '../ui.js'
import { get } from '../api.js'
import { need, refresh, store } from '../state.js'
import { idea, open, waits, tally } from '../model.js'
import { ideaRows } from '../rows.js'
import { count, at, next, number, every, left, now, day } from '../format.js'
import { AGENTS, reader } from '../gates.js'
import { origin, from } from '../draft.js'

export const section = 'home'
export const title = () => 'Home'
const NEWEST = 8, SOME = 6
export const load = async () => {
  const [log] = await Promise.all([get('/activity').catch(error => { if (error.code === 'not_built') return null; throw error }), need('library', 'projects', 'schedule')])
  return { log }
}
const ideas = () => store.library.ideas.map(raw => idea(raw, store.library.projects))

// One number that opens the list behind it.
const stat = (glyph, name, value, text, href, waits, more) => h('a.stat', { href, class: waits ? 'is-on' : null, 'data-keep': `stat-${name}` }, h('span.stat-name', icon(glyph), name), h('span.stat-value', more, value), h('span.stat-note.clip', text))

export const render = ({ log }, ctx) => {
  const root = h('div.fill')
  let events = log?.events ?? [], fresh = 0
  const known = new Set(store.library.ideas.map(raw => `${raw.id}:${raw.revision}`)), pendingBefore = store.library.pending.length
  const items = open(ideas()), shown = items.slice(0, NEWEST), heading = h('span.card-note', { role: 'status' })
  from('Home', '/', items)
  const list = shown.length ? ideaRows({ items: shown, current: origin.last, label: 'Newest ideas', onchange: ({ current }) => { origin.last = current?.id; draw() } }) : null
  const strip = h('nav.stats', { 'aria-label': 'What needs you' }), acts = h('div.slot'), side = h('div.home-side')

  const numbers = all => {
    const decide = all.filter(waits), newest = open(decide)[0], compare = store.library.pending, reviews = store.schedule.targets.filter(one => one.schedule.pending), run = store.state.run, last = store.state.last_run
    return [
      stat('ideas', 'To decide', number(decide.length), newest ? ['Newest ', time(newest.updated, at)] : all.length ? 'You decided on every idea' : 'No ideas yet', '/ideas', decide.length > 0),
      stat('compare', 'Results to compare', number(compare.length), compare.length ? 'They look like ideas you have' : 'Nothing waits', '/updates', compare.length > 0),
      stat('calendar', 'Reads to review', number(reviews.length), reviews.length ? reviews.map(one => one.name).join(', ') : 'Nothing waits', reviews.length === 1 ? `/schedule/${reviews[0].kind}/${encodeURIComponent(reviews[0].target)}` : '/schedule', reviews.length > 0),
      run ? stat('agent', 'Agent run', h('span', { 'data-until': run.expires }, left(run.expires - now())), `${run.state === 'working' ? `${reader(run)} is working` : `Waiting for ${AGENTS[run.agent]}`}, ${run.target.name}`, `/runs/${run.id}`, true)
        : stat('agent', 'Agent run', 'None', last ? ['Last ', time(last.ended, at)] : 'Get ideas from a project to start one', last ? `/runs/${last.id}` : '/projects', false)]
  }
  const projects = () => {
    const open = tally(store.library.ideas).projects, all = store.projects
    return card('Projects', { more: h('a.btn.icon.slim.quiet', { href: '/add', 'aria-label': 'Add a project', title: 'Add a project', 'data-keep': 'add' }, icon('plus')), foot: all.length > SOME && link(`All ${number(all.length)} projects`, '/projects') },
      all.length ? h('ul.lines', [...all].sort((a, b) => (b.last_read ?? 0) - (a.last_read ?? 0)).slice(0, SOME).map(one => h('li', h('a.line', { href: `/projects/${one.id}`, 'data-keep': `home-${one.id}` }, badge({ mark: one.mark, off: one.state === 'disconnected' }), h('span.line-main', h('span.clip', one.name), h('small.clip', one.state === 'disconnected' ? 'Disconnected' : one.state === 'not_found' ? 'Not found at the last read' : one.last_read ? ['Read ', time(one.last_read, at)] : 'Not read yet')), h('span.line-end', open[one.id] ? count(open[one.id], 'idea') : 'No ideas')))))
        : h('p.card-text', 'Link a folder or a public GitHub repository to get ideas for it.'))
  }
  const reads = () => {
    const set = store.schedule.targets.filter(one => one.schedule.mode === 'review_first'), on = store.schedule.runner.active
    return card('Next scheduled reads', { more: link('Schedule', '/schedule') },
      set.length > 0 && !on && h('p.card-text.is-note', icon('info'), 'Schedules are off, so nothing will run.'),
      set.length ? h('ul.lines', set.sort((a, b) => a.schedule.due - b.schedule.due).slice(0, 4).map(one => h('li', h('a.line', { href: '/schedule', 'data-keep': `plan-${one.target}` }, badge({ mark: one.kind === 'project' ? one.mark : null }), h('span.line-main', h('span.clip', one.name), h('small', every(one.schedule.hours))), h('span.line-end', on ? time(one.schedule.due, next) : 'Off')))))
        : h('p.card-text', 'None. NeedHound reads only when you ask.'))
  }
  const KIND = { read: ['file', 'Read'], search: ['discover', 'Search'], run: ['agent', 'Agent run'], check: ['check', 'Your check'], schedule: ['calendar', 'Scheduled read'], project: ['folder', 'Project change'] }
  const latest = () => events.length > 0 && card('Latest activity', { more: link('Activity', '/activity') },
    h('ul.lines', events.slice(0, 4).map(one => h('li', h('a.line', { href: one.link, 'data-keep': `event-${one.id}` }, h('span.line-mark', icon(KIND[one.kind][0])), h('span.line-main', h('span.clip', `${KIND[one.kind][1]}, ${one.target.name}`), one.ended ? h('small.clip', { title: one.text }, one.text) : busy(one.text)), h('span.line-end', time(one.started, day)))))))
  const draw = () => {
    const all = ideas(), rest = open(all).length
    put(strip, numbers(all)); put(side, projects(), reads(), latest())
    put(heading, count(rest, 'idea'))
    put(acts, fresh > 0 && button(`Show ${count(fresh, 'update')}`, () => ctx.reload(), { glyph: 'again', keep: 'updates' }), go('Search public reports', '/discover', { glyph: 'discover' }), go('Add a project', '/add', { glyph: 'plus', kind: 'main' }))
  }
  // New data never moves the rows. The user asks for it.
  ctx.changed = async () => {
    await refresh('library', 'schedule', 'projects')
    events = (await get('/activity').catch(() => null))?.events ?? events
    fresh = store.library.ideas.filter(raw => !known.has(`${raw.id}:${raw.revision}`)).length + Math.max(0, store.library.pending.length - pendingBefore)
    const keep = root.contains(document.activeElement) && document.activeElement.dataset.keep
    draw()
    if (keep && document.activeElement === document.body) [...root.querySelectorAll('[data-keep]')].find(node => node.dataset.keep === keep)?.focus({ preventScroll: true })
  }
  if (ctx.back && origin.last) ctx.focus = () => list?.focusCurrent()

  const start = (glyph, name, text, href, action) => h('li.start', h('span.empty-mark', icon(glyph, 20)), h('h3', name), h('p', text), go(action, href, { kind: 'main' }))
  const linked = store.projects.length, decided = store.library.ideas.length
  const main = list ? card('Newest ideas', { more: heading, kind: 'is-list', foot: link(items.length > NEWEST ? `See all ${count(items.length, 'idea')}` : 'Open the full list', '/ideas') }, list)
    : decided ? card('Newest ideas', {}, empty('done', 'You decided on every idea', 'New ideas appear here after your agent looks at a project or at public reports.', go('Saved ideas', '/library/saved'), go('Dismissed ideas', '/library/dismissed')))
    : linked ? card('Get your first ideas', {}, h('p.card-text', 'Your projects are linked. Choose what your agent may read to get the first ideas.'), h('ul.lines.is-tall', store.projects.slice(0, NEWEST).map(one => h('li.line', badge(one, true), h('span.line-main', h('span', one.name), h('small', one.last_read ? ['Read ', time(one.last_read, at)] : 'Not read yet')), go('Get ideas', `/projects/${one.id}?next=read`, { keep: `get-${one.id}`, 'aria-label': `Get ideas for ${one.name}` })))))
    : card('Start with one of these', { more: link('See an example', '/example') }, h('ul.starts', start('folder', 'Improve a project', 'Link a folder or a public GitHub repository and get ideas with evidence. You approve every read first.', '/add', 'Add a project'), start('discover', 'Find something new', 'Search public reports for a need that nobody has met yet. You see every request first.', '/discover', 'Search public reports')))
  draw()
  return put(root, page({ title: 'Home', acts }, strip, h('div.home-grid', main, side)))
}
