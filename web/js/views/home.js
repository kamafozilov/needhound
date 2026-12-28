import { h, put, button, go, link, icon, badge, time, page, card, empty, waiting as busy, redraw } from '../ui.js'
import { get } from '../api.js'
import { need, refresh, store } from '../state.js'
import { idea, newest, open, waits, tally } from '../model.js'
import { ideaRows } from '../rows.js'
import { count, at, due, number, every, left, now, brisk } from '../format.js'
import { called } from '../gates.js'
import { nextStep } from './projects.js'
import { origin, from } from '../draft.js'

export const section = 'home'
export const title = () => 'Home'
const NEWEST = 8, SOME = 5
export const load = async () => {
  const [log, topics] = await Promise.all([get('/activity'), get('/public/discover'), need('library', 'projects', 'schedule')])
  return { log, topics }
}
const ideas = () => store.library.ideas.map(raw => idea(raw, store.library.projects))

// One number that opens the list behind it.
const stat = (glyph, name, value, text, href, waits) => h('a.stat', { href, class: waits && 'is-on', 'data-keep': `stat-${name}` }, h('span.stat-name', icon(glyph), name), h('span.stat-value', number(value)), h('span.stat-note.clip', text))
const latestOf = (items, word) => { const last = items.map(item => item.decided).filter(Boolean).sort().at(-1); return last ? [`${word} `, time(last, at)] : `${word} on a date that was not recorded` }

export const render = ({ log, topics }, ctx) => {
  const root = h('div.fill')
  let { events } = log, fresh = 0
  const items = open(ideas()), shown = items.slice(0, NEWEST), heading = h('span.card-note', { role: 'status' })
  const known = new Set(items.map(item => item.id))
  from('Home', '/', items)
  const list = shown.length ? ideaRows({ items: shown, current: origin.last, label: 'Newest ideas', onchange: ({ current }) => { origin.last = current?.id; draw() } }) : null
  const strip = h('nav.stats', { 'aria-label': 'Your ideas' }), acts = h('div.slot'), side = h('div.home-side'), live = h('div.slot')

  const numbers = all => {
    const decide = all.filter(waits).sort(newest(item => item.updated)), saved = all.filter(item => item.decision === 'saved'), built = all.filter(item => item.decision === 'implemented')
    const compare = store.library.pending.length, reviews = store.schedule.targets.filter(one => one.schedule.pending)
    return [
      stat('ideas', 'To decide', decide.length, decide.length ? ['Newest ', time(decide[0].updated, at)] : all.length ? 'You decided on every idea' : 'No ideas yet', '/ideas', decide.length > 0),
      stat('tray', 'To review', compare + reviews.length, compare + reviews.length ? [compare && count(compare, 'result to compare', 'results to compare'), reviews.length && count(reviews.length, 'scheduled read')].filter(Boolean).join(', ') : 'Nothing is waiting',
        !compare && reviews.length === 1 ? `/schedule/${reviews[0].kind}/${encodeURIComponent(reviews[0].target)}` : '/updates', compare + reviews.length > 0),
      stat('bookmark', 'Saved', saved.length, saved.length ? latestOf(saved, 'Last saved') : 'Ideas you want to keep', '/library/saved'),
      stat('built', 'Implemented', built.length, built.length ? latestOf(built, 'Last marked') : 'Ideas you have built', '/library/implemented')]
  }
  // An open run needs attention only while it is open.
  const band = () => {
    const { run } = store.state
    return run && h('section.band', { 'aria-label': 'Open run' }, h('span.band-mark', icon('agent', 18)), h('div.band-text', h('p.strong', run.state === 'working' ? `${called(run)} is working on ${run.target.name}` : `${run.target.name} is waiting for ${called(run).replace('Your', 'your')}`), h('p.small', run.state === 'working' ? 'The result appears here when it is ready.' : 'Start the agent before the time runs out.')),
      h('p.band-time', h('b', { 'data-until': run.expires }, left(run.expires - now())), h('small', 'left')), go('Open the run', `/runs/${run.id}`, { kind: 'main', keep: 'open-run' }))
  }
  // What to do next with each project. Those that wait for something come first.
  const projects = () => {
    const open = tally(store.library.ideas).projects, all = store.projects, decide = new Map()
    for (const item of ideas()) if (waits(item) && item.from.id) decide.set(item.from.id, (decide.get(item.from.id) ?? 0) + 1)
    // Deciding on what is already there comes before asking for more.
    const steps = new Map(all.map(one => { const next = nextStep(one, open[one.id]), some = decide.get(one.id); return [one, next[1] === 'Get ideas' && some ? [next[0], `Decide on ${number(some)}`, `/ideas?project=${one.id}`] : next] }))
    const rank = one => one.state === 'disconnected' ? 3 : steps.get(one)[3] || one.schedule.pending ? 0 : !one.last_read ? 1 : 2
    return card('Next for your projects', { more: all.length > SOME && link(`All ${number(all.length)}`, '/projects') },
      all.length ? h('ul.lines', all.toSorted((a, b) => rank(a) - rank(b) || (b.last_read ?? 0) - (a.last_read ?? 0)).slice(0, SOME).map(one => { const [state, action, href, bad] = steps.get(one); return h('li.line', badge({ mark: one.mark, off: one.state === 'disconnected' }), h('span.line-main', h('a.quiet-link.clip', { href: `/projects/${one.id}`, 'data-keep': `home-${one.id}` }, one.name), h('small.clip', { class: bad && 'is-bad', title: bad ? state : null }, bad || one.state === 'disconnected' || one.schedule.pending ? state : one.last_read ? ['Read ', time(one.last_read, at)] : 'Not read yet')), go(action, href, { kind: 'slim', keep: `next-${one.id}`, 'aria-label': `${action}: ${one.name}` })) }))
        : [h('p.card-text', 'Link a folder or a public GitHub repository to get ideas for it.'), h('div.card-pad.row-btns', go('Add a project', '/add', { keep: 'side-add' }))])
  }
  const reads = () => {
    const set = store.schedule.targets.filter(one => one.schedule.mode === 'review_first'), on = store.schedule.runner.active
    return card('Next scheduled reads', { more: link('Schedule', '/schedule') },
      set.length > 0 && !on && h('p.card-text.is-note', icon('info'), 'Schedules are off, so nothing will run.'),
      set.length ? h('ul.lines', set.sort((a, b) => a.schedule.due - b.schedule.due).slice(0, 4).map(one => h('li', h('a.line', { href: '/schedule', 'data-keep': `plan-${one.target}` }, badge({ mark: one.kind === 'project' ? one.mark : null }), h('span.line-main', h('span.clip', one.name), h('small', every(one.schedule.hours))), h('span.line-end', on ? time(one.schedule.due, due) : 'Off')))))
        : h('p.card-text', 'None. NeedHound reads only when you ask.'))
  }
  const discover = () => {
    const next = topics.filter(one => one.pending || one.proposals || one.partial || !one.analyses)
    if (!next.length) return null
    const rank = one => one.pending ? 0 : one.proposals ? 1 : 2
    return card('Discover', { more: link('All topics', '/discover') }, h('ul.lines', next.toSorted((a, b) => rank(a) - rank(b)).slice(0, SOME).map(one => {
      const topic = encodeURIComponent(one.topic), open = `/discover/${topic}`
      const note = one.pending ? 'New reports to review' : one.proposals ? count(one.proposals, 'proposal to check', 'proposals to check') : one.partial ? 'Search incomplete' : one.unchanged ? 'Same reports as last time' : 'No new local proposal'
      return h('li.line', badge({}), h('span.line-main', h('a.quiet-link.clip', { href: open }, one.topic), h('small', note)), go(one.pending ? 'Review' : one.proposals || one.partial ? 'Open' : 'Search again', one.pending ? `/schedule/discover/${topic}` : one.proposals || one.partial ? open : `${open}?next=search`, { kind: 'slim' }))
    })))
  }
  const KIND = { read: ['file', 'Read'], search: ['discover', 'Search'], run: ['agent', 'Agent run'], check: ['check', 'Your check'], schedule: ['calendar', 'Scheduled read'], project: ['folder', 'Project change'] }
  const latest = () => events.length > 0 && card('Latest activity', { more: link('Activity', '/activity') },
    h('ul.lines', events.slice(0, 4).map(one => h('li', h('a.line', { href: one.link, 'data-keep': `event-${one.id}` }, h('span.line-mark', icon(KIND[one.kind][0])), h('span.line-main', h('span.clip', `${KIND[one.kind][1]}, ${one.target.name}`), one.ended ? h('small.clip', { title: one.text }, one.text) : busy(one.text)), h('span.line-end', time(one.started, brisk)))))))
  const draw = () => {
    const all = ideas(), rest = all.filter(waits).length
    redraw(live, band()); redraw(strip, numbers(all)); redraw(side, discover(), (store.projects.length || !topics.length) && projects(), reads(), latest())
    put(heading, `${number(rest)} to decide`)
    redraw(acts, fresh > 0 && button(`Show ${count(fresh, 'update')}`, () => ctx.reload(), { glyph: 'again', keep: 'updates' }), go('Search public reports', '/discover', { glyph: 'discover' }), go('Add a project', '/add', { glyph: 'plus', kind: 'main' }))
  }
  // The numbers follow at once. New ideas never move the rows, so the user asks for them.
  ctx.changed = async () => {
    const before = JSON.stringify([store.library, store.projects])
    await refresh('library', 'schedule', 'projects')
    events = (await get('/activity').catch(() => null))?.events ?? events
    topics = await get('/public/discover').catch(() => topics)
    if (!ctx.active()) return
    if (!list && JSON.stringify([store.library, store.projects]) !== before) return ctx.reload({ hold: true })
    list?.sync()
    fresh = open(ideas()).filter(item => !known.has(item.id)).length
    draw()
  }
  if (ctx.back && origin.last) ctx.focus = () => list?.focusCurrent()

  const start = (glyph, name, text, href, action) => h('li.start', h('span.empty-mark', icon(glyph, 20)), h('h3', name), h('p', text), go(action, href, { kind: 'main' }))
  const linked = store.projects.length, decided = store.library.ideas.length
  const first = one => { const [state, action, href] = nextStep(one), off = one.state !== 'linked'; return h('li.line', badge({ mark: one.mark, off: one.state === 'disconnected' }, true), h('span.line-main', h('span', one.name), h('small', off ? state : one.last_read ? ['Read ', time(one.last_read, at)] : 'Not read yet')), go(action, href, { keep: `get-${one.id}`, 'aria-label': `${action} for ${one.name}` })) }
  const main = list ? card('Newest ideas', { more: heading, kind: 'is-list', foot: link('See all ideas', '/ideas') }, list)
    : decided ? card('Newest ideas', {}, empty('done', 'You decided on every idea', 'Check a proposal in Discover or ask your agent for more ideas.', go('Saved ideas', '/library/saved', { keep: 'saved' }), go('Dismissed ideas', '/library/dismissed')))
    : linked ? card('Get your first ideas', { foot: linked > NEWEST && link(`All ${number(linked)} projects`, '/projects') }, h('p.card-text', 'Your projects are linked. Choose what your agent may read to get the first ideas.'), h('ul.lines.is-tall', store.projects.slice(0, NEWEST).map(first)))
    : card('Where should NeedHound look?', { more: link('See an example', '/example') }, h('ul.starts', start('folder', 'Improve a project', 'Link a folder or a public GitHub repository and get ideas with evidence. You approve every read first.', '/add', 'Add a project'), start('discover', 'Find something new', 'Check local proposals from public reports. No project or agent required.', '/discover', 'Search public reports')))
  draw()
  return put(root, page({ title: 'Home', acts }, live, strip, h('div.home-grid', main, side)))
}
