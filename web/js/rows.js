// Idea rows on the map. Home, a project and a finished run all use this list.
import { h, put, button, act, badge, tone, time, icon, announce } from './ui.js'
import { forWhom, sources, DECIDED } from './model.js'
import { decide, fresh } from './decide.js'
import { day, count, mid } from './format.js'

const nodes = item => {
  const shown = item.evidence.slice(0, 4)
  return shown.map(source => h('span.node', { class: source.kind !== 'report' && 'is-file' }))
}
export const rowNear = item => h('div.row-near.near', { class: tone(item.from) },
    badge(item.from), h('div.row-need', h('p', item.needLine), h('small', `${item.from.name}, ${sources(item)}`)),
    h('span.trail', { 'aria-hidden': 'true' }, nodes(item)))
export const rowWater = item => h('div.row-gap', { class: tone(item.from) }, h('span.stones.is-two', { 'aria-hidden': 'true' }), h('span', h('span', h('span.sr', 'Gap: '), item.gapLine)), h('span.stones.is-two', { 'aria-hidden': 'true' }))
export const gone = item => item.resolved || item.decision === 'dismissed' || item.decision === 'implemented'

export const ideaRows = ({ items, current, label = 'Ideas', keepsAll = false, onchange = () => {} }) => {
  let shown = [...items], at = Math.max(0, shown.findIndex(item => item.id === current))
  const done = new Map(), saving = new Set(), decided = [], root = h('ol.rows', { 'aria-label': label, class: shown.length > 24 && 'is-long' }), rows = new Map()

  const undo = item => act('Undo', () => run(item.id, 'undo'), { 'data-keep': `undo-${item.id}`, 'aria-label': `Undo ${done.get(item.id)?.text.toLowerCase()} for ${item.title}` })

  const draw = item => {
    const index = shown.indexOf(item), on = index === at, receipt = done.get(item.id), away = gone(item) && !keepsAll
    const node = h('li.row.cols', { class: [on && 'is-on', away && receipt && 'is-gone'].filter(Boolean).join(' '), 'data-id': item.id })
    if (away && receipt) return put(node, rowNear(item), h('div'), h('div.row-idea.far', h('p.receipt', icon(item.decision === 'dismissed' ? 'close' : item.decision === 'implemented' ? 'built' : 'check'), h('span.clip', h('b', receipt.text), ' ', item.title), undo(item))))
    const [kind, who] = forWhom(item)
    const move = on ? 0 : -1, small = (name, glyph, action, pressed) => button('', () => run(item.id, action), { kind: 'slim icon', glyph, name, keep: `${action}-${item.id}`, tabindex: move, 'aria-pressed': pressed })
    put(node, rowNear(item), rowWater(item), h('div.row-idea.far',
      h('div.row-main',
        h('a.row-title.sign', { href: `/ideas/${encodeURIComponent(item.id)}`, class: on && 'is-on', tabindex: move, title: item.title.length > 70 ? item.title : null, 'data-keep': `row-${item.id}`, onfocus: () => pick(shown.indexOf(shown.find(other => other.id === item.id))) }, h('span', item.title)),
        h('p.row-sub', receipt ? [h('span.strong', receipt.text), undo(item)] : [kind && h('span.strong', kind), h('span', who)])),
      h('div.row-side',
        h('div.row-date', time(item.updated, value => (item.revision > 1 ? 'Updated ' : '') + (item.revision > 1 ? mid(day(value)) : day(value))), item.decision === 'saved' && h('span.saved', { role: 'img', 'aria-label': 'Saved' }, icon('bookmark!', 18))),
        h('div.row-acts', item.decision === 'saved' ? small('Remove from Saved', 'bookmark!', 'unsave') : small('Save', 'bookmark', 'save'),
          small('Dismiss', 'close', 'dismiss'), small('Mark as implemented', 'built', 'implement')))))
    return node
  }
  const paint = item => { const node = draw(item), old = rows.get(item.id); rows.set(item.id, node); if (old) old.replaceWith(node); return node }
  const pick = index => {
    if (index === at || !shown[index]) return
    const before = shown[at], focused = document.activeElement?.dataset?.keep
    at = index
    if (before) rows.get(before.id)?.classList.remove('is-on'), swap(before, false)
    swap(shown[at], true)
    onchange({ current: shown[at], items: shown })
    if (focused && document.activeElement?.dataset?.keep !== focused) root.querySelector(`[data-keep="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true })
  }
  // Moving only changes two rows, so a long list stays quick.
  const swap = (item, on) => {
    const node = rows.get(item.id)
    node.classList.toggle('is-on', on)
    node.querySelector('.row-title')?.classList.toggle('is-on', on)
    for (const control of node.querySelectorAll('.row-title, .row-acts .btn')) control.tabIndex = on ? 0 : -1
  }
  const title = index => rows.get(shown[index]?.id)?.querySelector('.row-title')
  const move = (step, from = at + step) => { let next = from; while (shown[next] && !title(next)) next += step; if (shown[next]) { pick(next); title(next).focus({ preventScroll: true }); title(next).closest('.row').scrollIntoView({ block: 'nearest' }) } }
  const run = async (id, action) => {
    if (saving.has(id)) return
    const index = shown.findIndex(item => item.id === id), before = shown[index]
    saving.add(id)
    const { item, error } = await decide(before, action, () => root.isConnected && run(id, action))
    saving.delete(id)
    if (error && !item) return
    shown[index] = item
    if (error && gone(item) && !keepsAll) done.set(id, { text: `${{ dismissed: 'Dismissed', implemented: 'Implemented' }[item.decision] ?? 'Closed'} in another window` })
    if (!error) { const place = decided.lastIndexOf(id); if (place >= 0) decided.splice(place, 1); if (action === 'undo') done.delete(id); else done.set(id, { text: DECIDED[action] }), decided.push(id) }
    const inside = root.contains(document.activeElement), leaving = gone(item) && !keepsAll
    paint(item)
    if (leaving) {
      const rest = shown.findIndex((other, place) => place > index && !gone(other)), earlier = shown.findLastIndex((other, place) => place < index && !gone(other)), next = rest >= 0 ? rest : earlier
      if (next >= 0) { at = -1; pick(next); if (inside) title(next).focus({ preventScroll: true }) } else if (inside) rows.get(id).querySelector('.link')?.focus()
    } else { if (at !== index) { const old = shown[at]; at = index; if (old) paint(old); paint(item) } if (inside) title(index)?.focus({ preventScroll: true }) }
    const rest = shown.filter(other => !gone(other)).length
    if (!error) announce(`${DECIDED[action]}: ${item.title}. ${count(rest, 'idea')} left.`)
    onchange({ current: shown[at], items: shown })
  }
  root.addEventListener('keydown', event => {
    if (event.ctrlKey || event.metaKey || event.altKey) return
    const key = event.key.length === 1 ? event.key.toLowerCase() : event.key, item = shown[at]
    const action = { s: item?.decision === 'saved' ? 'unsave' : 'save', i: 'implement', d: 'dismiss' }[key]
    if (key === 'ArrowDown' || key === 'j') move(1)
    else if (key === 'ArrowUp' || key === 'k') move(-1)
    else if (key === 'Home') move(1, 0)
    else if (key === 'End') move(-1, shown.length - 1)
    else if (event.repeat) return
    else if (key === 'z' && decided.length) run(decided.at(-1), 'undo')
    else if (action && item && event.target.closest('.row')?.dataset.id === item.id) run(item.id, action)
    else return
    event.preventDefault()
  })
  while (shown[at] && gone(shown[at]) && !keepsAll) at++
  put(root, shown.map(paint))
  root.focusCurrent = () => { const node = title(at); node?.focus({ preventScroll: true }); node?.closest('.row').scrollIntoView({ block: 'center' }) }
  root.current = () => shown[at]
  return root
}
export { fresh }
