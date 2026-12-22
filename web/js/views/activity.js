import { h, button, go, link, badge, icon, page, card, empty, select, time, waiting, redraw, focus } from '../ui.js'
import { get } from '../api.js'
import { need } from '../state.js'
import { bytes, day, at } from '../format.js'

export const section = 'activity'
export const title = () => 'Activity'
const KIND = { read: 'Read files', search: 'Searched public reports', run: 'Agent run', check: 'Your check', schedule: 'Scheduled read', project: 'Project change' }
const GLYPH = { read: 'file', search: 'discover', run: 'agent', check: 'check', schedule: 'calendar', project: 'folder' }
const BAD = { failed: 'Failed', partial: 'Not complete', interrupted: 'Interrupted', expired: 'Time ran out', disconnected: 'Agent closed' }
const path = target => target ? `/activity?target=${encodeURIComponent(target)}` : '/activity'
const ask = (target, before) => get(`/activity?${new URLSearchParams({ ...(target && { target }), ...(before && { before }) })}`)
export const load = async ({ query }) => { await need('projects'); const target = query.get('target') ?? ''; return { target, log: await ask(target) } }

export const render = ({ target, log }, ctx) => {
  const root = h('div.fill')
  let news = null
  const next = one => ({ read: ['Read again', `/projects/${one.target.id}?next=read`], search: ['Search again', `/discover/${encodeURIComponent(one.target.id)}?next=search`], run: one.target.kind === 'project' ? ['Choose evidence again', `/projects/${one.target.id}?next=read`] : one.target.kind === 'topic' ? ['Choose reports again', `/discover/${encodeURIComponent(one.target.id)}`] : ['Try again', `/runs/new?idea=${one.target.id}`], schedule: ['Open Schedule', '/schedule'] })[one.kind]
  const row = one => {
    const name = one.kind === 'schedule' && one.target.kind === 'topic' ? 'Scheduled search' : KIND[one.kind], bad = BAD[one.outcome], mark = one.mark ?? log.targets.find(two => two.id === one.target.id)?.mark, step = bad && next(one)
    return h('li.entry.is-event', h('p.when', time(one.started, value => at(value).split(', ')[1])), h('span.event-mark', { class: bad && 'is-bad' }, icon(bad ? 'alert' : GLYPH[one.kind])),
      h('div.event-text', h('p', h('a.entry-title', { href: one.link, 'data-keep': one.id }, name), h('span.event-for', badge({ mark: one.target.kind === 'topic' ? null : mark }), h('span.clip', one.target.name))), h('div.small.soft', bad && h('span.is-bad.strong', `${bad}. `), one.ended ? one.text : waiting(one.text))),
      h('p.event-out', one.left_computer ? [icon('out', 14), h('span', one.out.bytes ? [`${bytes(one.out.bytes)} to `, h('span.strong', one.out.left)] : [one.out.what, ' to ', h('span.strong', one.out.left)])] : h('span.faint', 'Stayed on this computer')),
      h('div.entry-act', step && go(step[0], step[1], { kind: 'slim', keep: `next-${one.id}` })))
  }
  const days = () => { const groups = new Map(); for (const one of log.events) { const name = day(one.started); groups.set(name, [...(groups.get(name) ?? []), one]) } return [...groups].map(([name, list]) => h('section', { 'aria-label': name }, h('h2.day', name), h('ul.ledger', list.map(row)))) }
  const show = () => { log = news; news = null; draw(); focus(root.querySelector('.entry-title')) }
  const older = async () => { const extra = await ask(target, log.more); log = { ...log, events: [...log.events, ...extra.events], more: extra.more }; draw() }
  const draw = () => {
    const here = log.targets.find(one => one.id === target), fact = (name, one) => h('div', h('dt', name), h('dd', one ? [time(one.at), h('small', one.text)] : 'None yet'))
    const kinds = { project: 'Project', topic: 'Topic' }, choices = [['', 'Everything'], ...log.targets.map(one => [one.id, log.targets.some(two => two !== one && two.name === one.name) ? `${one.name} (${kinds[one.kind]})` : one.name])]
    if (target && !here) choices.push([target, 'Removed'])
    redraw(root, page({ title: 'Activity', note: 'Every read, search, agent run and check, and what left your computer.' },
      log.targets.length > 0 && h('div.toolbar', select('Show activity for', choices, target, id => ctx.go(path(id), { hold: true })), target && link('Show everything', '/activity', { 'data-keep': 'all' }), news && h('div.push', button('Show new activity', show, { glyph: 'again', kind: 'main', keep: 'news' }))),
      here && h('dl.strip', fact('Last attempt', here.attempt), fact('Last complete result', here.complete)),
      log.events.length ? h('section.card.events', days(), log.more && h('footer.card-foot', button('Show older activity', older, { kind: 'slim quiet', glyph: 'down' })))
        : h('section.card', empty('activity', target ? 'Nothing here yet' : 'No activity yet', target ? here ? `NeedHound has no record for ${here.name}.` : 'NeedHound has no record for this address. The project or topic was removed.' : 'Every read, search, agent run and check will appear here, with what left your computer.', target ? go('Show everything', '/activity', { keep: 'everything' }) : go('Go to Home', '/', { kind: 'main' })))))
  }
  // New lines never push away the line that the person reads. Lines that are here already change in place.
  ctx.changed = async () => {
    const now = await ask(target), here = new Map(log.events.map(one => [one.id, one])), same = new Map(now.events.map(one => [one.id, one]))
    if (!log.events.length) log = now
    else { news = now.events.some(one => !here.has(one.id)) ? now : null; log = { ...log, targets: now.targets, events: log.events.map(one => same.get(one.id) ?? one) } }
    draw()
  }
  draw()
  return root
}
