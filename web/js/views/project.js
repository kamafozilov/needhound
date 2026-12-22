import { h, put, button, go, act, back, badge, time, icon, say, copy, notice } from '../ui.js'
import { get, prepare } from '../api.js'
import { need, refresh, store } from '../state.js'
import { idea, open } from '../model.js'
import { ideaRows } from '../rows.js'
import { river } from './home.js'
import { placeOf } from './projects.js'
import { readAgain, live } from '../reading.js'
import { AGENTS } from '../gates.js'
import { origin } from '../draft.js'
import { at, count, every } from '../format.js'

export const section = 'projects'
export const title = data => data.project.name
export const load = async ({ params, query }) => {
  await need('library', 'projects')
  const project = store.projects.find(one => one.id === params.id); if (!project) throw Object.assign(new Error(), { status: 404, what: 'project' })
  const [results, agents] = await Promise.all([get(`/projects/${params.id}/results`), get('/agents')]); store.agents = agents
  const result = params.reference && results.find(one => one.reference === params.reference)
  if (params.reference && !result) throw Object.assign(new Error(), { status: 404, what: 'result' })
  return { project, results, result, agents, next: query.get('next') }
}
const DECISION = { active: 'Not decided', saved: 'Saved', dismissed: 'Dismissed', implemented: 'Implemented' }
const ideasOf = result => result.ideas.map(id => store.library.ideas.find(raw => raw.id === id)).filter(Boolean).map(raw => idea(raw, store.library.projects))

export const render = (data, ctx) => data.result ? old(data) : page(data, ctx)

const page = ({ project, results, agents, next }, ctx) => {
  const root = h('div.fill'), home = `/projects/${project.id}`
  Object.assign(origin, { name: project.name, href: home })
  const draw = () => {
    const item = store.projects.find(one => one.id === project.id), plan = item.schedule, folder = item.source === 'folder', run = store.state.run?.target.id === project.id && store.state.run
    const all = store.library.ideas.map(raw => idea(raw, store.library.projects)).filter(one => one.from.id === project.id), items = open(all), off = item.state === 'disconnected', lost = item.state === 'not_found', blocked = off || lost || plan.pending || run
    const reasons = results.filter(one => one.reason), only = results.length > 0 && reasons.length === results.length
    const notes = [
      off && say('NeedHound does not read it, schedule it or share it. A new read that you approve connects it again.', { title: 'This project is disconnected', actions: button('Reconnect', start) }),
      lost && folder && say(`It is not at ${item.root} any more. If you moved it, show NeedHound the new place and keep the ideas.`, { kind: 'alert', title: 'The folder was not found', actions: [go('Locate folder', `${home}/manage?next=locate`), button('Try to read again', start, { kind: 'quiet' })] }),
      lost && !folder && say('It may be private, renamed or deleted. Your ideas are safe.', { kind: 'alert', title: 'GitHub did not show this repository', actions: button('Check again', start) }),
      !off && plan.pending && say('Review it before you start a new read.', { title: 'A scheduled read is waiting', actions: go('Review', `/schedule/project/${project.id}`, { kind: 'main' }) }),
      run && say(run.state === 'working' ? 'Your agent is working on this project now.' : 'It waits for your agent to start.', { title: 'A run is open', actions: go('Open the run', `/runs/${run.id}`, { kind: 'main' }) }),
      !agents.some(one => one.added) && !off && !run && say('Reading works without one. To get ideas, connect Claude Code or Codex.', { title: 'No agent is connected yet', actions: go('Connect an agent', '/settings/agents') })].filter(Boolean)
    const head = h('div.results-head', h('div.topic-head', back('Projects', '/projects'), badge({ mark: item.mark, off }, true), h('h1', { tabindex: -1 }, item.name),
        h('div.row-btns', !blocked && items.length > 0 && button('Get ideas', start, { kind: 'main' }), !off && !lost && go(plan.mode === 'review_first' ? 'Change the schedule' : 'Set a schedule', `/schedule/project/${project.id}?set=1`, { glyph: 'clock', kind: 'quiet' }), go('Manage', `${home}/manage`, { glyph: 'settings', kind: 'quiet' }))),
      h('ul.coverage', h('li', icon(item.source === 'github' ? 'repo' : 'folder', 18), h('span.mono', placeOf(item))), h('li', icon('file', 18), h('span', item.last_read ? ['Read ', time(item.last_read, at)] : 'Not read yet', item.last_read && !item.eligible && !blocked && ', before NeedHound last started')), h('li', icon('clock', 18), plan.mode === 'review_first' ? every(plan.hours) : 'Read only when you ask')), notes)
    const history = h('section.results-list', h('h2', 'Results'), h('ul.ledger', results.map(one => { const made = ideasOf(one); return h('li.entry', h('div', h('a.entry-title', { href: `${home}/results/${one.reference}`, 'data-keep': one.reference }, one.reason ? 'Not enough evidence' : made.length ? made.map(two => two.title).join(', ') : 'Ideas removed'), h('p.small.faint', one.reason ?? made.map(two => DECISION[two.decision]).join(', '))), h('p.small', AGENTS[one.agent] ?? 'Agent not recorded', one.commit && [', commit ', h('span.mono', one.commit.slice(0, 7))]), h('p.small.faint', time(one.recorded))) })))
    const empty = (sign, title, text, actions) => h('div.blank', h('div.blank-near.near', h('h2', title), h('p.lead', text), h('div.row-btns', actions)), h('div'), h('div.blank-far.far', h('p.sign.is-off', sign)))
    const body = items.length ? [h('div.cols.map-head', h('p', 'What was reported'), h('p', 'The gap'), h('h2', count(items.length, 'idea'))), ideaRows({ items, label: `Ideas for ${item.name}` })]
      : !results.length ? empty('Ideas appear here', 'No result yet', 'Choose what your agent may read. The first ideas come from your own files.', !blocked && button('Get ideas', start, { kind: 'main', keep: 'first' }))
      : only ? empty('No idea so far', 'The agent found too little evidence', reasons[0].reason, !blocked && button('Choose other evidence', start, { kind: 'main' }))
      : empty('Nothing left to decide', 'You decided on every idea', 'Your decisions are in the Library. A new run may find more.', [!blocked && button('Get ideas', start, { kind: 'main', keep: 'first' }), go('Open the Library', '/library/saved')])
    put(root, h('div.map.project', { class: !items.length && 'home-wide' }, river(), head, body, results.length > 0 && h('div.run-foot', history)))
  }
  const start = async () => {
    const item = store.projects.find(one => one.id === project.id)
    if (item.state === 'linked' && live(project.id)) return ctx.go(`/runs/new?project=${project.id}`)
    try { await readAgain(root, ctx, item, { leave: () => { draw(); root.querySelector('h1').focus({ preventScroll: true }) } }) }
    catch (error) {
      if (error.code === 'pending_review') return ctx.go(`/schedule/project/${project.id}`)
      if (error.code === 'folder_not_found') { item.state = 'not_found'; return draw() }
      if (error.code === 'not_found') return ctx.reload()
      notice(error.message, { kind: 'alert' })
    }
  }
  ctx.changed = async () => { if (!root.querySelector('.project')) return; await refresh('library', 'projects'); if (!store.projects.some(one => one.id === project.id)) return ctx.reload(); results = await get(`/projects/${project.id}/results`); if (root.querySelector('.project')) draw() }
  draw()
  if (next === 'read') start()
  return root
}

// One earlier result. Decisions shown here are always the current ones.
const old = ({ project, result }) => {
  const items = ideasOf(result)
  return h('div.map.project', river(), h('div.results-head', h('div.topic-head', back(project.name, `/projects/${project.id}`), badge(project, true), h('h1', { tabindex: -1 }, result.reason ? 'Not enough evidence' : `Result for ${project.name}`), h('div.row-btns', button('Copy as JSON', event => copy(JSON.stringify({ ...result, ideas: items.map(one => one.raw) }, null, 2), event.currentTarget), { glyph: 'copy', kind: 'quiet' }))),
      h('ul.coverage', h('li', icon('clock', 18), time(result.recorded)), h('li', icon('terminal', 18), AGENTS[result.agent] ?? 'Agent not recorded'), result.commit && h('li', icon('repo', 18), h('span', 'Commit ', h('span.mono', result.commit.slice(0, 7)))))),
    items.length ? [h('div.cols.map-head', h('p', 'What was reported'), h('p', 'The gap'), h('h2', count(items.length, 'idea'))), ideaRows({ items, keepsAll: true, label: 'Ideas in this result' })]
      : h('div.blank', h('div.blank-near.near', h('h2', result.reason ? 'What the agent said' : 'Nothing to show'), h('p.lead', result.reason ?? 'The ideas in this result were removed.')), h('div'), h('div.blank-far.far', h('p.sign.is-off', 'No idea'), h('p.soft', 'Agent’s claim, not checked.'))))
}
