// Idea rows. Home, Ideas, a project and a finished run all use this list.
import { h, put, button, act, badge, time, icon, kind, announce } from './ui.js'
import { gone, elsewhere, moved, DECIDED } from './model.js'
import { decide, fresh } from './decide.js'
import { day, count, mid } from './format.js'

const updated = item => time(item.updated, value => item.revision > 1 ? `Updated ${mid(day(value))}` : day(value))
// What a person can still do with an idea. A letter works only for a button that is there.
const choices = item => item.decision === 'dismissed' || item.decision === 'implemented' ? [['restore', 'Restore', 'undo']]
  : [item.decision === 'saved' ? ['unsave', 'Remove from Saved', 'bookmark!'] : ['save', 'Save', 'bookmark'], ['dismiss', 'Dismiss', 'dismiss'], ['implement', 'Mark as implemented', 'built']]
const STATE = { saved: 'Saved', dismissed: 'Dismissed', implemented: 'Implemented' }
const RECEIPT = { dismiss: 'dismiss', implement: 'built', save: 'bookmark!', unsave: 'bookmark' }

// A long list opens with the rows around the reader. The others follow in short steps, so nothing waits for them.
const LONG = 40, AROUND = 20, STEP = 8

// `leaves` says which ideas no longer belong here. Such a row stays as a receipt with Undo until the list is opened again.
export const ideaRows = ({ items, current, label = 'Ideas', leaves: left = gone, date = updated, missing = item => item.gapLine, own, states, also = () => null, onchange = () => {} }) => {
  const leaves = item => item.removed || left(item)
  let shown = [...items], at = Math.max(0, shown.findIndex(item => item.id === current))
  const done = new Map(), saving = new Set(), decided = [], root = h('ol.rows', { 'aria-label': label, class: [shown.length > 24 && 'is-long', own && 'is-own'].filter(Boolean).join(' ') || null }), rows = new Map(), later = new Set()

  const undo = item => act('Undo', () => run(item.id, 'undo'), { 'data-keep': `undo-${item.id}`, 'aria-label': `Undo ${done.get(item.id)?.text.toLowerCase()} for ${item.title}` })

  // The buttons of a row are hidden until the pointer or the focus is on it, so they are made at that moment.
  const acts = (item, on) => choices(item).map(([action, name, glyph]) => button('', () => run(item.id, action), { kind: 'slim icon', glyph, name, keep: `${action}-${item.id}`, tabindex: on ? 0 : -1 }))
  const equip = item => { const box = item && rows.get(item.id)?.querySelector('.row-acts'); if (box && !box.firstChild) put(box, acts(item, shown[at] === item)) }
  const draw = (item, node) => {
    const on = shown.indexOf(item) === at, receipt = done.get(item.id), from = badge(item.from, true)
    node.className = ['row', on && 'is-on', leaves(item) && receipt && 'is-gone'].filter(Boolean).join(' ')
    if (leaves(item) && receipt) return put(node, from, h('p.receipt', icon(receipt.glyph), h('b', receipt.text), h('span.clip', item.title), !receipt.final && undo(item)))
    const move = on ? 0 : -1
    return put(node, from,
      h('div.row-main', h('a.row-title', { href: `/ideas/${encodeURIComponent(item.id)}`, tabindex: move, 'data-keep': `row-${item.id}`, onfocus: () => pick(shown.findIndex(other => other.id === item.id)) }, item.title),
        h('p.row-sub', receipt ? [h('span.strong', receipt.text), !receipt.final && undo(item)] : [states && gone(item) && h('span.strong', item.resolved ? 'Resolved' : STATE[item.decision]), also(item) && h('span.strong.also', also(item)), item.audience || 'Audience not recorded'])),
      h('p.row-need', missing(item)),
      h('div.row-kind', !own && h('span.row-from.clip', { title: item.from.topic ?? item.from.name }, item.from.topic ?? item.from.name), kind(item)),
      h('div.row-side', h('p.row-date', item.decision === 'saved' && h('span.saved', { role: 'img', 'aria-label': 'Saved' }, icon('bookmark!', 14)), date(item)),
        h('div.row-acts', (on || node.matches(':hover')) && acts(item, on))))
  }
  const paint = item => { later.delete(item.id); return draw(item, rows.get(item.id)) }
  const fill = item => { if (item && later.has(item.id)) paint(item) }
  const pick = index => {
    if (index === at || !shown[index]) return
    const before = shown[at], focused = document.activeElement?.dataset?.keep
    at = index
    if (before) swap(before, false)
    swap(shown[at], true)
    onchange({ current: shown[at], items: shown })
    if (focused && document.activeElement?.dataset?.keep !== focused) root.querySelector(`[data-keep="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true })
  }
  // Moving only changes two rows, so a long list stays quick.
  const swap = (item, on) => {
    const node = rows.get(item.id)
    if (on) { fill(item); equip(item) }
    node.classList.toggle('is-on', on)
    for (const control of node.querySelectorAll('.row-title, .row-acts .btn')) control.tabIndex = on ? 0 : -1
  }
  const title = index => { fill(shown[index]); return rows.get(shown[index]?.id)?.querySelector('.row-title') }
  const move = (step, from = at + step) => { let next = from; while (shown[next] && !title(next)) next += step; if (shown[next]) { pick(next); title(next).focus({ preventScroll: true }); title(next).closest('.row').scrollIntoView({ block: 'nearest' }) } }
  // The nearest row that still belongs here: the next one, or the one before.
  const beside = index => { const next = shown.findIndex((item, place) => place > index && !leaves(item)); return next >= 0 ? next : shown.findLastIndex((item, place) => place < index && !leaves(item)) }
  const run = async (id, action) => {
    if (saving.has(id)) return
    const index = shown.findIndex(item => item.id === id), before = shown[index]
    saving.add(id)
    const { item, error } = await decide(before, action, () => root.isConnected && run(id, action))
    saving.delete(id)
    if (error && !item) return
    shown[index] = item
    if (error && moved(before, item)) done.set(id, { ...elsewhere(before, item), glyph: 'info' })
    if (!error) { const place = decided.lastIndexOf(id); if (place >= 0) decided.splice(place, 1); if (action === 'undo') done.delete(id); else done.set(id, { text: DECIDED[action], glyph: RECEIPT[action] ?? 'check' }), decided.push(id) }
    const inside = root.contains(document.activeElement), leaving = leaves(item)
    paint(item)
    if (leaving) {
      const next = beside(index)
      if (next >= 0) { at = -1; pick(next); if (inside) title(next).focus({ preventScroll: true }) } else if (inside) rows.get(id).querySelector('.link')?.focus()
    } else { if (at !== index) { const old = shown[at]; at = index; if (old) paint(old); paint(item) } if (inside) title(index)?.focus({ preventScroll: true }) }
    const rest = shown.filter(other => !leaves(other)).length
    if (!error) announce(`${DECIDED[action]}: ${item.title}. ${count(rest, 'idea')} left.`)
    onchange({ current: shown[at], items: shown })
  }
  root.addEventListener('keydown', event => {
    if (event.ctrlKey || event.metaKey || event.altKey) return
    const key = event.key.length === 1 ? event.key.toLowerCase() : event.key, item = shown[at]
    const wanted = { s: ['save', 'unsave'], i: ['implement'], d: ['dismiss'] }[key], action = item && wanted && choices(item).map(([name]) => name).find(name => wanted.includes(name))
    if (key === 'ArrowDown' || key === 'j') move(1)
    else if (key === 'ArrowUp' || key === 'k') move(-1)
    else if (key === 'Home') move(1, 0)
    else if (key === 'End') move(-1, shown.length - 1)
    else if (event.repeat) return
    else if (key === 'z' && decided.length) run(decided.at(-1), 'undo')
    else if (action && event.target.closest('.row')?.dataset.id === item.id) run(item.id, action)
    else return
    event.preventDefault()
  })
  root.addEventListener('mouseover', event => { const id = event.target.closest('.row')?.dataset.id; if (id) equip(shown.find(item => item.id === id)) })
  while (shown[at] && leaves(shown[at])) at++
  for (const [index, item] of shown.entries()) {
    rows.set(item.id, h('li.row', { 'data-id': item.id })); later.add(item.id)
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
      shown[index] = item; done.set(item.id, { ...elsewhere(before, item), glyph: 'info' })
      const keep = rows.get(item.id).contains(document.activeElement) && document.activeElement.dataset.keep
      paint(item)
      if (index === at && leaves(item) && beside(index) >= 0) { at = -1; pick(beside(index)) }
      if (keep) (root.querySelector(`[data-keep="${CSS.escape(keep)}"]`) ?? rows.get(item.id).querySelector('.link') ?? title(at))?.focus({ preventScroll: true })
    }
    onchange({ current: shown[at], items: shown })
  }
  root.focusCurrent = () => { const node = title(at); node?.focus({ preventScroll: true }); node?.closest('.row').scrollIntoView({ block: 'center' }) }
  root.current = () => shown[at]
  return root
}

// The names of the columns, for a wide list. A screen reader gets them from the rows.
export const rowsHead = ({ missing = 'What is missing', date = 'Updated', own } = {}) => h('div.row.rows-head', { class: own && 'is-own', 'aria-hidden': 'true' }, h('span'), h('span', 'Idea'), h('span.row-need', missing), h('div.row-kind', !own && h('span', 'From'), h('span', 'Type')), h('span.row-side', date))
