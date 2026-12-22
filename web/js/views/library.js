import { h, put, button, go, act, tabs, badge, time, icon, announce, notice } from '../ui.js'
import { need, store, refresh } from '../state.js'
import { idea, kindOf, DECIDED } from '../model.js'
import { decide } from '../decide.js'
import { day, count } from '../format.js'
import { origin } from '../draft.js'

export const section = 'library'
const TABS = {
  saved: { name: 'Saved', has: item => item.decision === 'saved', when: item => item.decided, act: ['unsave', 'Remove from Saved'], none: ['Nothing saved yet', 'Save an idea on Home to keep it here. It also stays on Home until you decide.'] },
  dismissed: { name: 'Dismissed', has: item => item.decision === 'dismissed', when: item => item.decided, act: ['restore', 'Restore'], none: ['Nothing dismissed', 'Ideas you dismiss leave Home and wait here. You can restore them at any time.'] },
  implemented: { name: 'Implemented', has: item => item.decision === 'implemented', when: item => item.decided, act: ['restore', 'Restore'], none: ['Nothing implemented yet', 'Mark an idea as implemented when you have built it. It then moves here.'] },
  resolved: { name: 'Resolved', has: item => item.resolved, when: item => item.checks[0].checked, none: ['No gap was closed', 'When another tool closes a gap, open the idea and mark the gap as closed. The idea then moves here, and your decision stays the same.'] }
}
export const title = data => `${TABS[data.tab].name}, Library`
export const load = async ({ params }) => {
  if (!TABS[params.tab]) throw Object.assign(new Error(), { status: 404, what: 'page' })
  await need('library', 'projects'); return { tab: params.tab }
}
export const render = ({ tab }, ctx) => {
  const root = h('div.plain.library'), here = TABS[tab], done = new Map()
  Object.assign(origin, { name: here.name, href: `/library/${tab}` })
  const all = () => store.library.ideas.map(raw => idea(raw, store.library.projects))
  let shown = all().filter(here.has).sort((a, b) => here.when(a) < here.when(b) ? 1 : -1).map(item => item.id)
  const run = async (item, action) => {
    const { item: next, error } = await decide(item, action, () => root.isConnected && run(item, action)); if (error && !next) return
    action === 'undo' ? done.delete(item.id) : !error && done.set(item.id, DECIDED[action]); draw()
    const row = root.querySelector(`[data-id="${CSS.escape(item.id)}"]`); (row?.querySelector('.entry-act .link, .entry-act .btn') ?? root.querySelector('h1')).focus({ preventScroll: true })
    announce(action === 'undo' ? `Undone: ${item.title}` : `${DECIDED[action]}: ${item.title}`)
  }
  const row = item => {
    const text = done.get(item.id), also = tab === 'resolved' ? { saved: 'also saved', dismissed: 'also dismissed', implemented: 'also implemented' }[item.decision] : item.resolved && 'also resolved'
    return h('li.entry', { 'data-id': item.id, class: text && 'is-gone' }, h('div.entry-name', badge(item.from), h('div', h('a.entry-title.sign', { href: `/ideas/${encodeURIComponent(item.id)}`, 'data-keep': item.id }, item.title), h('p.small.faint', [kindOf(item) ?? 'Type not recorded', item.from.name, also].filter(Boolean).join(', ')))),
      h('p.lib-gap', tab === 'resolved' ? ['Closed by ', h('span.strong', item.checks[0].source)] : item.gapLine), h('p.lib-date.faint', time(here.when(item), day)),
      h('div.entry-act', text ? [h('span.strong', text), act('Undo', () => run(item, 'undo'), { 'aria-label': `Undo ${text.toLowerCase()} for ${item.title}` })] : here.act ? button(here.act[1], () => run(item, here.act[0]), { kind: 'slim', name: `${here.act[1]}: ${item.title}`, title: null, keep: `act-${item.id}` }) : go('Open', `/ideas/${encodeURIComponent(item.id)}`, { kind: 'slim', 'aria-label': `Open ${item.title}`, keep: `open-${item.id}` })))
  }
  const draw = () => {
    const items = all(), list = shown.map(id => items.find(item => item.id === id)).filter(Boolean)
    put(root, h('div.head', h('h1', { tabindex: -1 }, 'Library'), h('div.push', tabs('Library', Object.entries(TABS).map(([key, one]) => [`/library/${key}`, one.name, items.filter(one.has).length]), `/library/${tab}`))),
      list.length ? [h('div.entry.ledger-head', { 'aria-hidden': 'true' }, h('span', 'Idea'), h('span', tab === 'resolved' ? 'What closed the gap' : 'The gap'), h('span', here.name)), h('ul.ledger', { 'aria-label': `${here.name}, ${count(list.length, 'idea')}`, class: list.length > 24 && 'is-long' }, list.map(row))]
        : h('div.empty', h('p.sign.is-off', here.none[0]), h('p.lead', here.none[1]), go('Go to Home', '/', { kind: 'main' })))
  }
  ctx.changed = async () => { await refresh('library'); shown = [...new Set([...shown, ...all().filter(here.has).map(item => item.id)])]; draw() }
  draw()
  return root
}
