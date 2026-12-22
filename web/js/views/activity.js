import { h, put, button, go, badge, icon, time, facts, waiting, redraw } from '../ui.js'
import { get } from '../api.js'
import { need } from '../state.js'
import { bytes, day, at, seconds } from '../format.js'

export const section = 'activity'
export const title = () => 'Activity'
const KIND = { read: ['file', 'Read files'], search: ['topic', 'Searched public reports'], run: ['terminal', 'Agent run'], check: ['check', 'Your check'], schedule: ['clock', 'Scheduled read'], project: ['folder', 'Project change'] }
const BAD = { failed: 'Failed', partial: 'Not complete', interrupted: 'Interrupted', expired: 'Time ran out', disconnected: 'Agent closed' }
const path = target => target ? `/activity?target=${encodeURIComponent(target)}` : '/activity'
const ask = (target, before) => get(`/activity?${new URLSearchParams({ ...(target && { target }), ...(before && { before }) })}`)
export const load = async ({ query }) => { await need('projects'); const target = query.get('target') ?? ''; return { target, log: await ask(target) } }

export const render = ({ target, log }, ctx) => {
  const root = h('div.fill'), here = log.targets.find(one => one.id === target)
  const next = one => ({ read: ['Read again', `/projects/${one.target.id}?next=read`], search: ['Search again', `/discover/${encodeURIComponent(one.target.id)}?next=search`], run: one.target.kind === 'project' ? ['Choose evidence again', `/projects/${one.target.id}?next=read`] : one.target.kind === 'topic' ? ['Choose reports again', `/discover/${encodeURIComponent(one.target.id)}`] : ['Try again', `/runs/new?idea=${one.target.id}`], schedule: ['Open Schedule', '/schedule'] })[one.kind]
  const row = one => {
    const [glyph, name] = KIND[one.kind], bad = BAD[one.outcome], mark = log.targets.find(two => two.id === one.target.id)?.mark, step = bad && next(one)
    return h('li.entry', { class: bad && 'is-bad' }, h('p.when', time(one.started, value => at(value).split(', ')[1])),
      h('div.entry-name', badge({ mark: one.target.kind === 'project' ? mark ?? 0 : null }), h('div', h('p', h('a.entry-title', { href: one.link, 'data-keep': one.id }, name), h('span.soft', ` ${one.target.name}`)), h('p.small.soft', bad && h('span.bad', icon('alert', 15), `${bad}. `), one.ended ? one.text : waiting(one.text)))),
      h('p.out', one.left_computer ? [icon('out', 16), h('span', one.out.bytes ? [`${bytes(one.out.bytes)} to `, h('span.strong', one.out.left)] : [one.out.what, ' to ', h('span.strong', one.out.left)])] : h('span.faint', 'Stayed on this computer')),
      h('div.entry-act', step && go(step[0], step[1], { kind: 'slim', keep: `next-${one.id}` })))
  }
  const days = () => { const groups = new Map(); for (const one of log.events) { const name = day(one.started); groups.set(name, [...(groups.get(name) ?? []), one]) } return [...groups].map(([name, list]) => h('section', h('h2.day', name), h('ul.ledger', list.map(row)))) }
  const draw = () => redraw(root, h('div.split.activity', h('aside', h('h1', { tabindex: -1 }, 'Activity'), log.targets.length > 0 && h('nav.places.is-tall', { 'aria-label': 'Show activity for' }, h('a', { href: path(''), 'aria-current': target ? null : 'page', 'data-keep': 'all' }, 'Everything'), log.targets.map(one => h('a', { href: path(one.id), 'aria-current': one.id === target ? 'page' : null, 'data-keep': one.id }, badge({ mark: one.kind === 'project' ? one.mark : null }), h('span.clip', one.name))))),
    h('div', here && h('div.panel.last-two', h('div', h('p.label', 'Last attempt'), here.attempt ? h('p', h('span.strong', time(here.attempt.at)), ', ', here.attempt.text) : h('p.soft', 'None yet')), h('div', h('p.label', 'Last complete result'), here.complete ? h('p', h('span.strong', time(here.complete.at)), ', ', here.complete.text) : h('p.soft', 'None yet'))),
      log.events.length ? days() : h('div.empty', h('p.sign.is-off', here ? 'Nothing here yet' : 'No activity yet'), h('p.lead', here ? `NeedHound has no record for ${here.name}.` : 'Every read, search, agent run and check will appear here, with what left your computer.'), here ? go('Show everything', '/activity') : go('Go to Home', '/', { kind: 'main' })),
      log.more && h('p.more-row', button('Show older activity', async () => { const extra = await ask(target, log.more); log = { ...log, events: [...log.events, ...extra.events], more: extra.more }; draw() })))))
  ctx.changed = async () => { log = await ask(target); draw() }
  draw()
  return root
}
