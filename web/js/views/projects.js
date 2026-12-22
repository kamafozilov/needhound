import { h, put, go, button, badge, tone, time, icon } from '../ui.js'
import { need, refresh, store } from '../state.js'
import { idea, open } from '../model.js'
import { river } from './home.js'
import { count, at, every, day } from '../format.js'

export const section = 'projects'
export const title = () => 'Projects'
export const load = async () => { await need('library', 'projects'); return {} }
export const placeOf = project => project.source === 'github' ? `github.com/${project.repository}` : project.root

export const render = (_, ctx) => {
  const root = h('div.map.discover.projects')
  const row = project => {
    const plan = project.schedule, all = store.library.ideas.map(raw => idea(raw, store.library.projects)).filter(item => item.from.id === project.id), mine = open(all), home = `/projects/${project.id}`
    const off = project.state === 'disconnected', lost = project.state === 'not_found', failed = project.last_error
    const far = off ? ['Disconnected. Its ideas and history stay', go('Reconnect', `${home}?next=read`, { kind: 'slim' })]
      : lost && project.source === 'github' ? ['GitHub did not show it at the last read', go('Check again', `${home}?next=read`, { kind: 'slim' })]
      : lost ? ['The folder was not found at the last read', go('Locate folder', `${home}/manage`, { kind: 'slim', keep: `fix-${project.id}` })]
      : plan.pending ? ['A scheduled read is waiting for you', go('Review', `/schedule/project/${project.id}`, { kind: 'slim main' })]
      : failed ? [failed.replace(/[.]$/, ''), go('Read again', `${home}?next=read`, { kind: 'slim' })]
      : !mine.length ? [all.length ? 'Nothing left to decide' : project.last_result ? 'No idea so far' : 'No result yet', go('Get ideas', `${home}?next=read`, { kind: 'slim' })] : null
    return h('li.row.cols', { class: off && 'is-gone' }, h('div.row-near.near', { class: tone(project) }, badge({ mark: project.mark, off }), h('div.row-need', h('p', h('a.topic-link', { href: home, 'data-keep': home }, project.name)), h('small.mono.clip', { title: placeOf(project) }, placeOf(project)), h('small', project.last_read ? `Read ${at(project.last_read)}` : 'Not read yet', plan.mode === 'review_first' && `, ${every(plan.hours).toLowerCase()}`)),
        h('span.trail', { class: far && 'is-short', 'aria-hidden': 'true' }), far && h('span.stop', { 'aria-hidden': 'true' })),
      h('div.row-gap', { class: tone(project) }, !far && h('span.stones', { 'aria-hidden': 'true' })),
      h('div.row-idea.far', far ? [h('p.no-idea', far[0]), h('div.row-side', far[1])] : [h('div.row-main', h('a.row-title.is-flat.sign', { href: `/ideas/${mine[0].id}`, 'data-keep': mine[0].id }, h('span', mine[0].title)), h('p.row-sub', h('span', mine.length > 1 ? `and ${count(mine.length - 1, 'more idea')}` : '1 idea', project.last_result && `, last result ${at(project.last_result)}`))), h('div.row-side', go('Get ideas', `${home}?next=read`, { kind: 'slim quiet', keep: `get-${project.id}`, 'aria-label': `Get ideas for ${project.name}` }))]))
  }
  const draw = () => {
    const list = store.projects
    put(root, river(), h('div.map-bar', h('h1', { tabindex: -1 }, 'Projects'), list.length > 0 && h('div.push', go('Add a project', '/add', { glyph: 'plus' }))),
      list.length ? [h('div.cols.map-head.is-plain', h('p', 'Linked projects'), h('p'), h('p', 'Newest idea')), h('ul.rows', list.map(row))]
        : h('div.blank', h('div.blank-near.near', h('h2', 'No projects yet'), h('p.lead', 'Link a folder on this computer or a public GitHub repository. You approve each file before it is read.'), h('div.row-btns', go('Add a project', '/add', { kind: 'main' }))), h('div'), h('div.blank-far.far', h('p.sign.is-off', 'Its ideas appear here'), h('p.soft', 'You can also start without a project.'), h('p.after', go('Search public reports', '/discover')))))
  }
  ctx.changed = async () => { await refresh('projects', 'library'); draw() }
  draw()
  return root
}
