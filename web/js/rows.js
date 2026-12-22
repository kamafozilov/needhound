// Idea rows on the map. Home, a project and a finished run all use this list.
import { h, put, button, act, badge, tone, time, icon, announce } from './ui.js'
import { forWhom, sources, elsewhere, moved, DECIDED } from './model.js'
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
export const gone = item => item.resolved || item.removed || item.decision === 'dismissed' || item.decision === 'implemented'

// A long list opens with the rows around the reader. The others follow in short steps, so nothing waits for them.
const LONG = 40, AROUND = 20, STEP = 8

export const ideaRows = ({ items, current, label = 'Ideas', keepsAll = false, onchange = () => {} }) => {
  let shown = [...items], at = Math.max(0, shown.findIndex(item => item.id === current))
  const done = new Map(), saving = new Set(), decided = [], root = h('ol.rows', { 'aria-label': label, class: shown.length > 24 && 'is-long' }), rows = new Map(), later = new Set()

  const undo = item => act('Undo', () => run(item.id, 'undo'), { 'data-keep': `undo-${item.id}`, 'aria-label': `Undo ${done.get(item.id)?.text.toLowerCase()} for ${item.title}` })

  // The buttons of a row are hidden until the pointer or the focus is on it, so they are made at that moment.
  const acts = (item, on) => {
    const small = (name, glyph, action) => button('', () => run(item.id, action), { kind: 'slim icon', glyph, name, keep: `${action}-${item.id}`, tabindex: on ? 0 : -1 })
    return [item.decision === 'saved' ? small('Remove from Saved', 'bookmark!', 'unsave') : small('Save', 'bookmark', 'save'), small('Dismiss', 'close', 'dismiss'), small('Mark as implemented', 'built', 'implement')]
  }
  const equip = item => { const box = item && rows.get(item.id)?.querySelector('.row-acts'); if (box && !box.firstChild) put(box, acts(item, shown[at] === item)) }
  const draw = (item, node) => {
    const index = shown.indexOf(item), on = index === at, receipt = done.get(item.id), away = gone(item) && !keepsAll
    node.className = ['row cols', on && 'is-on', away && receipt && 'is-gone'].filter(Boolean).join(' ')
    if (away && receipt) return put(node, rowNear(item), h('div'), h('div.row-idea.far', h('p.receipt', icon(item.decision === 'dismissed' ? 'close' : item.decision === 'implemented' ? 'built' : 'check'), h('span.clip', h('b', receipt.text), ' ', item.title), !receipt.final && undo(item))))
    const [kind, who] = forWhom(item)
    const move = on ? 0 : -1
    put(node, rowNear(item), rowWater(item), h('div.row-idea.far',
      h('div.row-main',
        h('a.row-title.sign', { href: `/ideas/${encodeURIComponent(item.id)}`, class: on && 'is-on', tabindex: move, title: item.title.length > 70 ? item.title : null, 'data-keep': `row-${item.id}`, onfocus: () => pick(shown.indexOf(shown.find(other => other.id === item.id))) }, h('span', item.title)),
        h('p.row-sub', receipt ? [h('span.strong', receipt.text), !receipt.final && undo(item)] : [kind && h('span.strong', kind), h('span', who)])),
      h('div.row-side',
        h('div.row-date', time(item.updated, value => (item.revision > 1 ? 'Updated ' : '') + (item.revision > 1 ? mid(day(value)) : day(value))), item.decision === 'saved' && h('span.saved', { role: 'img', 'aria-label': 'Saved' }, icon('bookmark!', 18))),
        h('div.row-acts', (on || node.matches(':hover')) && acts(item, on)))))
    return node
  }
  const paint = item => { later.delete(item.id); return draw(item, rows.get(item.id)) }
  const fill = item => { if (item && later.has(item.id)) paint(item) }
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
    if (on) { fill(item); equip(item) }
    node.classList.toggle('is-on', on)
    node.querySelector('.row-title')?.classList.toggle('is-on', on)
    for (const control of node.querySelectorAll('.row-title, .row-acts .btn')) control.tabIndex = on ? 0 : -1
  }
  const title = index => { fill(shown[index]); return rows.get(shown[index]?.id)?.querySelector('.row-title') }
  const move = (step, from = at + step) => { let next = from; while (shown[next] && !title(next)) next += step; if (shown[next]) { pick(next); title(next).focus({ preventScroll: true }); title(next).closest('.row').scrollIntoView({ block: 'nearest' }) } }
  // The nearest row that still waits for a decision: the next one, or the one before.
  const beside = index => { const next = shown.findIndex((item, place) => place > index && !gone(item)); return next >= 0 ? next : shown.findLastIndex((item, place) => place < index && !gone(item)) }
  const run = async (id, action) => {
    if (saving.has(id)) return
    const index = shown.findIndex(item => item.id === id), before = shown[index]
    saving.add(id)
    const { item, error } = await decide(before, action, () => root.isConnected && run(id, action))
    saving.delete(id)
    if (error && !item) return
    shown[index] = item
    if (error && moved(before, item)) done.set(id, elsewhere(before, item))
    if (!error) { const place = decided.lastIndexOf(id); if (place >= 0) decided.splice(place, 1); if (action === 'undo') done.delete(id); else done.set(id, { text: DECIDED[action] }), decided.push(id) }
    const inside = root.contains(document.activeElement), leaving = gone(item) && !keepsAll
    paint(item)
    if (leaving) {
      const next = beside(index)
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
  root.addEventListener('mouseover', event => { const id = event.target.closest('.row')?.dataset.id; if (id) equip(shown.find(item => item.id === id)) })
  while (shown[at] && gone(shown[at]) && !keepsAll) at++
  for (const [index, item] of shown.entries()) {
    rows.set(item.id, h('li.row.cols', { 'data-id': item.id })); later.add(item.id)
    if (shown.length <= LONG || index < AROUND || Math.abs(index - at) < AROUND) paint(item)
  }
  put(root, ...rows.values())
  let placed = false
  const rest = () => {
    if (placed && !root.isConnected) return
    placed ||= root.isConnected
    if (placed) for (const end = performance.now() + STEP; later.size && performance.now() < end;) { const [id] = later; paint(shown.find(item => item.id === id)) }
    if (later.size) setTimeout(rest, placed ? 0 : 20)
  }
  if (later.size) setTimeout(rest)
  // Another window may have changed these ideas. A row stays where it is and says what happened.
  root.sync = () => {
    for (const [index, before] of shown.entries()) {
      if (saving.has(before.id)) continue
      const item = fresh(before.id) ?? { ...before, removed: true }
      if (!moved(before, item)) continue
      shown[index] = item; done.set(item.id, elsewhere(before, item))
      const keep = rows.get(item.id).contains(document.activeElement) && document.activeElement.dataset.keep
      paint(item)
      if (index === at && gone(item) && !keepsAll && beside(index) >= 0) { at = -1; pick(beside(index)) }
      if (keep) (root.querySelector(`[data-keep="${CSS.escape(keep)}"]`) ?? rows.get(item.id).querySelector('.link') ?? title(at))?.focus({ preventScroll: true })
    }
    onchange({ current: shown[at], items: shown })
  }
  root.focusCurrent = () => { const node = title(at); node?.focus({ preventScroll: true }); node?.closest('.row').scrollIntoView({ block: 'center' }) }
  root.current = () => shown[at]
  return root
}
export { fresh }
