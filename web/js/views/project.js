import { h, put, button, go, link, back, badge, time, icon, page as frame, card, empty, tabs, say, copy, notice } from '../ui.js'
import { get, prepare } from '../api.js'
import { need, refresh, store } from '../state.js'
import { idea, open } from '../model.js'
import { ideaRows, rowsHead } from '../rows.js'
import { placeOf } from './projects.js'
import { readAgain, live } from '../reading.js'
import { AGENTS, ready } from '../gates.js'
import { origin, from } from '../draft.js'
import { at, count, every } from '../format.js'

export const section = 'projects'
export const title = data => data.project.name
export const place = data => data?.project?.id
export const load = async ({ params, query }) => {
  await need('library', 'projects')
  const project = store.projects.find(one => one.id === params.id); if (!project) throw Object.assign(new Error(), { status: 404, what: 'project' })
  const [results, agents] = await Promise.all([get(`/projects/${params.id}/results`), get('/agents')]); store.agents = agents
  const result = params.reference && results.find(one => one.reference === params.reference)
  if (params.reference && !result) throw Object.assign(new Error(), { status: 404, what: 'result' })
  return { project, results, result, agents, next: query.get('next'), tab: query.get('tab') === 'results' ? 'results' : 'ideas' }
}
const DECISION = { active: 'Not decided', saved: 'Saved', dismissed: 'Dismissed', implemented: 'Implemented' }
const ideasOf = result => result.ideas.map(id => store.library.ideas.find(raw => raw.id === id)).filter(Boolean).map(raw => idea(raw, store.library.projects))
const waiting = result => (result.pending ?? []).map(id => store.library.pending.find(one => one.snapshot === id)).filter(Boolean)
const comparisons = pending => pending.length > 0 && card('Results to compare', { note: String(pending.length) },
  h('ul.ledger', pending.map(raw => {
    const item = idea(raw, store.library.projects)
    return h('li.entry.is-wait', h('div', h('p.entry-title', item.title), h('p.small.faint', item.gapLine)), go('Compare', `/updates/${raw.snapshot}`, { kind: 'slim', 'aria-label': `Compare ${item.title}` }))
  })))
const summary = result => result.reason ? 'Not enough evidence' : [result.ideas.length && count(result.ideas.length, 'idea'), result.pending?.length && `${result.pending.length} to compare`].filter(Boolean).join(', ') || 'Ideas removed'

// The head of a project is the same on its three tabs.
export const projectHead = (item, tab, { acts, ideas, results } = {}) => {
  const home = `/projects/${item.id}`
  return { crumb: back('Projects', '/projects'), mark: badge({ mark: item.mark, off: item.state === 'disconnected' }, true), title: item.name, acts, note: h('span.place', icon(item.source === 'github' ? 'repo' : 'folder', 14), h('span.mono', placeOf(item))),
    tabs: tabs('Project', [[home, 'Ideas', ideas], [`${home}?tab=results`, 'Results', results], [`${home}/manage`, 'Settings']], tab === 'ideas' ? home : tab === 'results' ? `${home}?tab=results` : `${home}/manage`) }
}

export const render = (data, ctx) => data.result ? old(data) : page(data, ctx)

const page = ({ project, results, agents, next, tab }, ctx) => {
  const root = h('div.fill'), home = `/projects/${project.id}`
  const draw = () => {
    const item = store.projects.find(one => one.id === project.id), plan = item.schedule, folder = item.source === 'folder', run = store.state.run?.target.id === project.id && store.state.run
    const all = store.library.ideas.map(raw => idea(raw, store.library.projects)).filter(one => one.from.id === project.id), items = open(all), off = item.state === 'disconnected', lost = item.state === 'not_found', blocked = off || lost || plan.pending || run
    const reasons = results.filter(one => one.reason), only = results.length > 0 && reasons.length === results.length, pending = results.flatMap(waiting)
    const notes = [
      off && say('NeedHound does not read it, schedule it or share it. A new read that you approve connects it again.', { title: 'This project is disconnected', actions: button('Reconnect', start) }),
      lost && folder && say(`The folder that NeedHound knows is not at ${item.root}. It was moved, deleted or replaced, for example by a new clone. Show NeedHound the folder to use, and the ideas stay.`, { kind: 'alert', title: 'The folder was not found', actions: [go('Locate folder', `${home}/manage?next=locate`), button('Try to read again', start, { kind: 'quiet' })] }),
      lost && !folder && say('It may be private, renamed or deleted. Your ideas are safe.', { kind: 'alert', title: 'GitHub did not show this repository', actions: button('Check again', start) }),
      !off && plan.pending && say('Review it before you start a new read.', { title: 'A scheduled read is waiting', actions: go('Review', `/schedule/project/${project.id}`, { kind: 'main' }) }),
      run && say(run.state === 'working' ? 'Your agent is working on this project now.' : 'It waits for your agent to start.', { title: 'A run is open', actions: go('Open the run', `/runs/${run.id}`, { kind: 'main' }) }),
      !agents.some(ready) && !off && !run && say('You can read files and review the text here. For new ideas, connect Claude Code, Codex or another MCP client.', { title: 'No agent is connected yet', actions: go('Connect an agent', '/settings/agents') })].filter(Boolean)
    const acts = [!off && !lost && go(plan.mode === 'review_first' ? 'Change the schedule' : 'Set a schedule', `/schedule/project/${project.id}?set=1`, { glyph: 'calendar' }), !blocked && button('Get ideas', start, { kind: 'main', glyph: 'agent' })]
    const fact = (name, ...value) => h('div', h('dt', name), h('dd', value)), newest = results[0]
    const state = h('dl.strip',
      fact('Last read', item.last_read ? time(item.last_read) : 'Not read yet', item.last_read && !item.eligible && !blocked && h('small', 'Before NeedHound last started'), !blocked && live(project.id) && h('small', link('Read again', `${home}?next=files`))),
      fact('Files', h('span.mono', item.files?.join(', ') || 'None yet')),
      fact('Last result', newest ? [time(newest.recorded), h('small', summary(newest))] : 'None yet'),
      fact('Schedule', plan.mode === 'review_first' ? every(plan.hours) : 'Read only when you ask'))
    if (tab === 'ideas') from(project.name, home, items)
    const list = tab === 'results' ? history()
      : items.length ? h('section.card.is-list', { 'aria-label': 'Ideas' }, rowsHead({ own: true }), ideaRows({ items, own: true, current: origin.last, label: `Ideas for ${item.name}`, onchange: ({ current }) => { origin.last = current?.id } }))
      : h('section.card', !results.length ? empty('ideas', 'No result yet', 'Choose what your agent may read. The first ideas come from your own files.', !blocked && button('Get ideas', start, { kind: 'main', keep: 'first' }))
        : only ? empty('ideas', 'The agent found too little evidence', reasons[0].reason, !blocked && button('Choose other evidence', start, { kind: 'main' }))
        : empty('done', 'You decided on every idea', 'Your decisions stay under Ideas. A new run may find more.', !blocked && button('Get ideas', start, { kind: 'main', keep: 'first' }), go('Saved ideas', `/library/saved?project=${project.id}`)))
    put(root, frame({ ...projectHead(item, tab, { acts, ideas: items.length, results: results.length }), kind: 'project' }, notes, state, tab === 'ideas' && comparisons(pending), list))
  }
  const history = () => !results.length ? h('section.card', empty('result', 'No result yet', 'Every answer from your agent stays here, also when it found no idea.'))
    : h('section.card', h('div.entry.is-result.ledger-head', { 'aria-hidden': 'true' }, ['Result', 'Decision', 'Agent', 'Returned'].map(name => h('span', name))), h('ul.ledger', { 'aria-label': 'Results' }, results.map(one => {
      const made = ideasOf(one), pending = waiting(one), titles = [...made.map(two => two.title), ...pending.map(raw => raw.recommendation.summary.title)]
      const decisions = made.map(two => two.resolved ? 'Resolved' : DECISION[two.decision])
      if (pending.length) decisions.push(`${pending.length} to compare`)
      return h('li.entry.is-result', h('div', h('a.entry-title', { href: `${home}/results/${one.reference}`, 'data-keep': one.reference }, titles.join(', ') || summary(one)), one.reason && h('p.small.faint', one.reason)), h('p.cell', decisions.join(', ') || h('span.faint', 'No idea')), h('p.cell', AGENTS[one.agent] ?? 'Not recorded', one.commit && [', ', h('span.mono', one.commit.slice(0, 7))]), h('p.cell', time(one.recorded)))
    })))
  const start = async () => {
    const item = store.projects.find(one => one.id === project.id)
    if (next !== 'files' && item.state === 'linked' && !item.last_error && !item.schedule.pending && live(project.id)) return ctx.go(`/runs/new?project=${project.id}`)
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
  if (next === 'read' || next === 'files') start()
  return root
}

// One earlier result. Decisions shown here are always the current ones.
const old = ({ project, result }) => {
  const items = ideasOf(result), pending = waiting(result), fact = (name, ...value) => h('div', h('dt', name), h('dd', value))
  from(`Result for ${project.name}`, `/projects/${project.id}/results/${result.reference}`, items)
  return frame({ crumb: back(project.name, `/projects/${project.id}?tab=results`), mark: badge(project, true), title: result.reason ? 'Not enough evidence' : `Result for ${project.name}`, acts: button('Copy as JSON', event => copy(JSON.stringify({ ...result, ideas: items.map(one => one.raw) }, null, 2), event.currentTarget), { glyph: 'copy' }), kind: 'project' },
    h('dl.strip', fact('Returned', time(result.recorded)), fact('Agent', AGENTS[result.agent] ?? 'Not recorded'), result.commit && fact('Commit', h('span.mono', result.commit.slice(0, 7))), fact('Ideas', summary(result))),
    comparisons(pending),
    items.length ? h('section.card.is-list', { 'aria-label': 'Ideas in this result' }, rowsHead({ own: true }), ideaRows({ items, own: true, states: true, leaves: () => false, label: 'Ideas in this result' }))
      : !pending.length && card(result.reason ? 'What the agent said' : 'Nothing to show', {}, h('p.card-text', result.reason ?? 'The ideas in this result were removed.'), result.reason && h('p.card-text.small.faint', 'Agent’s claim, not checked.')))
}
