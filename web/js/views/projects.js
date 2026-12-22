import { h, put, go, page, badge, empty, time } from '../ui.js'
import { need, refresh, store } from '../state.js'
import { tally } from '../model.js'
import { count, at, every, number } from '../format.js'

export const section = 'projects'
export const title = () => 'Projects'
export const load = async () => { await need('library', 'projects', 'schedule'); return {} }
export const placeOf = project => project.source === 'github' ? `github.com/${project.repository}` : project.root

export const render = (_, ctx) => {
  const root = h('div.fill')
  const row = (project, open) => {
    const plan = store.schedule.targets.find(one => one.target === project.id)?.schedule, home = `/projects/${project.id}`, off = project.state === 'disconnected', lost = project.state === 'not_found'
    const [state, action] = off ? ['Disconnected. Its ideas stay', go('Reconnect', `${home}?next=read`, { kind: 'slim', keep: `do-${project.id}` })]
      : lost ? ['Folder not found at the last read', go('Locate folder', `${home}/manage`, { kind: 'slim', keep: `do-${project.id}` })]
      : plan?.pending ? ['A scheduled read is waiting', go('Review', `/schedule/project/${project.id}`, { kind: 'slim', keep: `do-${project.id}` })]
      : project.last_error ? [project.last_error, go('Read again', `${home}?next=read`, { kind: 'slim', keep: `do-${project.id}` })]
      : [plan?.mode === 'review_first' ? every(plan.hours) : open ? 'Read when you ask' : project.last_result ? 'Nothing left to decide' : 'No result yet', go('Get ideas', `${home}?next=read`, { kind: 'slim', keep: `do-${project.id}`, 'aria-label': `Get ideas for ${project.name}` })]
    return h('li.entry.is-project', { class: off && 'is-off' }, h('div.entry-name', badge({ mark: project.mark, off }, true), h('div', h('a.entry-title', { href: home, 'data-keep': home }, project.name), h('p.mono.small.faint.clip', { title: placeOf(project) }, placeOf(project)))),
      h('p.cell', project.last_read ? time(project.last_read, at) : h('span.faint', 'Not read yet')), h('p.cell.nums', open ? h('a.quiet-link', { href: `/ideas?project=${project.id}`, 'data-keep': `ideas-${project.id}` }, count(open, 'open idea')) : h('span.faint', 'None')), h('p.cell', { class: (lost || project.last_error) && 'is-bad' }, state), h('div.entry-act', action))
  }
  const draw = () => {
    const list = store.projects, open = tally(store.library.ideas).projects
    put(root, page({ title: 'Projects', note: list.length ? `${count(list.length, 'project')} linked` : null, acts: go('Add a project', '/add', { glyph: 'plus', kind: 'main' }) },
      list.length ? h('section.card', h('div.entry.is-project.ledger-head', { 'aria-hidden': 'true' }, ['Project', 'Last read', 'Ideas', 'Schedule', ''].map(name => h('span', name))), h('ul.ledger', { 'aria-label': `Linked projects, ${number(list.length)}` }, list.map(one => row(one, open[one.id]))))
        : h('section.card', empty('projects', 'No projects yet', 'Link a folder on this computer or a public GitHub repository. You approve each file before it is read.', go('Add a project', '/add', { kind: 'main', keep: 'first' }), go('Search public reports', '/discover')))))
  }
  ctx.changed = async () => { await refresh('projects', 'library', 'schedule'); draw() }
  draw()
  return root
}
