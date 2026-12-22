import { h, put, go, page, badge, empty, time } from '../ui.js'
import { need, refresh, store } from '../state.js'
import { tally } from '../model.js'
import { count, every, number } from '../format.js'

export const section = 'projects'
export const title = () => 'Projects'
export const load = async () => { await need('library', 'projects'); return {} }
export const placeOf = project => project.source === 'github' ? `github.com/${project.repository}` : project.root

// What is true about a project now, and the one thing to do next: [state, action, address, needs attention].
export const nextStep = (project, open = 0) => {
  const home = `/projects/${project.id}`, read = `${home}?next=read`, plan = project.schedule
  if (project.state === 'disconnected') return ['Disconnected. Its ideas and history stay', 'Reconnect', read]
  if (project.state === 'not_found') return project.source === 'github' ? ['GitHub did not show it at the last read', 'Check again', read, true] : ['The folder was not found at the last read', 'Locate folder', `${home}/manage`, true]
  if (plan.pending) return ['A scheduled read is waiting for you', 'Review', `/schedule/project/${project.id}`]
  if (project.last_error) return [project.last_error.replace(/[.]$/, ''), 'Read again', read, true]
  const some = store.library.ideas.some(raw => raw.project_id === project.id)
  return [open ? plan.mode === 'review_first' ? every(plan.hours) : 'Read when you ask' : some ? 'Nothing left to decide' : project.last_result ? 'No idea so far' : 'No result yet', 'Get ideas', read]
}

export const render = (_, ctx) => {
  const root = h('div.fill')
  const row = (project, open) => {
    const home = `/projects/${project.id}`, off = project.state === 'disconnected', [state, action, href, bad] = nextStep(project, open)
    return h('li.entry.is-project', { class: off && 'is-off' }, h('div.entry-name', badge({ mark: project.mark, off }, true), h('div', h('a.entry-title', { href: home, 'data-keep': home }, project.name), h('p.mono.small.faint.clip', { title: placeOf(project) }, placeOf(project)))),
      h('p.cell', project.last_read ? time(project.last_read) : h('span.faint', 'Not read yet')), h('p.cell.nums', open ? h('a.quiet-link', { href: `/ideas?project=${project.id}`, 'data-keep': `ideas-${project.id}` }, count(open, 'open idea')) : h('span.faint', 'None')), h('p.cell', { class: bad && 'is-bad' }, state),
      h('div.entry-act', go(action, href, { kind: 'slim', keep: `do-${project.id}`, 'aria-label': `${action}${action === 'Get ideas' ? ' for' : ':'} ${project.name}` })))
  }
  const draw = () => {
    const list = store.projects, open = tally(store.library.ideas).projects
    put(root, page({ title: 'Projects', note: list.length ? `${count(list.length, 'project')} linked` : null, acts: go('Add a project', '/add', { glyph: 'plus', kind: 'main' }) },
      list.length ? h('section.card', h('div.entry.is-project.ledger-head', { 'aria-hidden': 'true' }, ['Project', 'Last read', 'Ideas', 'State', ''].map(name => h('span', name))), h('ul.ledger', { 'aria-label': `Linked projects, ${number(list.length)}` }, list.map(one => row(one, open[one.id]))))
        : h('section.card', empty('projects', 'No projects yet', 'Link a folder on this computer or a public GitHub repository. You approve each file before it is read.', go('Add a project', '/add', { kind: 'main', keep: 'first' }), go('Search public reports', '/discover')))))
  }
  ctx.changed = async () => { await refresh('projects', 'library'); draw() }
  draw()
  return root
}
