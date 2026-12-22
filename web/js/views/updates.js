import { h, button, go, act, back, badge, page, card, empty, time, say, notice, icon, redraw, focus } from '../ui.js'
import { prepare } from '../api.js'
import { need, refresh, store } from '../state.js'
import { idea, moved, target, cite, TEXTS } from '../model.js'
import { count, at, number } from '../format.js'

export const section = 'home'
export const title = data => data.one ? `Compare: ${data.one.title}` : 'New results to compare'
const shape = raw => ({ ...idea({ ...raw, id: raw.snapshot, revision: 1, history: [] }, store.library.projects), snapshot: raw.snapshot })
export const load = async ({ params }) => {
  await need('library', 'projects', 'schedule')
  if (!params.snapshot) return {}
  const raw = store.library.pending.find(one => one.snapshot === params.snapshot)
  return raw ? { one: shape(raw) } : { gone: true }
}
export const render = (data, ctx) => data.one ? compare(data.one, ctx) : overview(data.gone, ctx)

// Everything that waits for a review: results that look like an idea, and what the schedules found.
const overview = (gone, ctx) => {
  const root = h('div.fill')
  const row = (one, only) => h('li.entry.is-compare', h('div.entry-name', badge(one.from, true), h('div', h('p.entry-title', one.title), h('p.small.faint', `${one.from.topic ?? one.from.name}, `, time(one.recorded, at)))), h('p.cell', one.gapLine), h('div.entry-act', go('Compare', `/updates/${one.snapshot}`, { kind: only ? 'main slim' : 'slim', 'aria-label': `Compare ${one.title}` })))
  const read = one => h('li.entry.is-compare', h('div.entry-name', badge({ mark: one.kind === 'project' ? one.mark : null }, true), h('div', h('p.entry-title', one.name), h('p.small.faint', one.kind === 'project' ? 'Scheduled read' : 'Scheduled search', one.schedule.updated && [', ', time(one.schedule.updated, at)]))), h('p.cell', one.kind === 'project' ? 'New or changed text' : 'New reports'), h('div.entry-act', go('Review', `/schedule/${one.kind}/${encodeURIComponent(one.target)}`, { kind: 'slim', 'aria-label': `Review: ${one.name}` })))
  const draw = () => {
    const list = store.library.pending.map(shape), reads = store.schedule.targets.filter(one => one.schedule.pending)
    redraw(root, page({ crumb: back('Home', '/'), title: list.length ? 'New results to compare' : reads.length ? 'Scheduled reads to review' : 'Nothing to compare', note: list.length ? 'Each looks like an idea you already have. Compare them, then keep them apart or join them.' : reads.length ? 'Your schedules found something new. It waits here until you keep or discard it.' : 'When a new result looks like an idea you have, it waits here for you.' },
      gone && say('That result was already reviewed, here or in another window.'),
      list.length > 0 && h('section.card', { 'aria-label': 'New results' }, h('div.entry.is-compare.ledger-head', { 'aria-hidden': 'true' }, ['New result', 'The gap it names', ''].map(name => h('span', name))), h('ul.ledger', { 'aria-label': `New results, ${number(list.length)}` }, list.map(one => row(one, list.length === 1)))),
      reads.length > 0 && card(list.length ? 'Scheduled reads to review' : 'Waiting for you', { note: number(reads.length) }, h('ul.ledger', reads.map(read))),
      !list.length && !reads.length && h('section.card', empty('done', 'You are up to date', 'New results from your agent become ideas by themselves, unless they look like one you have.', go('Go to Home', '/', { kind: 'main' })))))
  }
  ctx.changed = async () => { await refresh('library', 'schedule'); if (ctx.active()) draw() }
  draw()
  return root
}

const words = text => new Set(text.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(word => word.length > 3))
const alike = (one, two) => { const a = words(`${one.title} ${one.gap}`), b = words(`${two.title} ${two.gap}`); return [...a].filter(word => b.has(word)).length }
const CHOICES = 6
const compare = (one, ctx) => {
  const root = h('div.fill')
  const all = () => store.library.ideas.map(raw => idea(raw, store.library.projects)).filter(item => one.kind === 'project' ? item.from.id === one.from.id : item.kind === 'discover').sort((a, b) => alike(one, b) - alike(one, a))
  let list = all(), whole = list.length <= CHOICES + 1
  let chosen = list.length === 1 || (list[0] && alike(one, list[0]) > 1 && alike(one, list[0]) > (list[1] ? alike(one, list[1]) : 0)) ? list[0] : null, found = null, trouble = null, over = false, working = false, open = !chosen, turn = 0
  const send = body => prepare(`/library/review/${one.snapshot}`, body)
  const about = () => ({ target: target(chosen), gap_version: chosen.checks[0]?.version ?? 0 })
  // After a refusal because something changed, nothing here can be pressed until the person looks again.
  const refused = error => { over = error.status === 409; trouble = { stale: 'This result or idea changed in another window. Nothing was saved.', already_reviewed: 'Another window already reviewed this result. Nothing was saved.' }[error.code] ?? `Nothing was saved. ${error.message.replace(' Nothing was saved.', '')}` }
  const look = async () => { const mine = ++turn; found = null; try { const next = await send({ action: 'compare', ...about() }); if (mine !== turn) return; found = next; trouble = null } catch (error) { if (mine !== turn) return; refused(error) } draw() }
  const settle = async (body, text) => {
    working = true; draw()
    let id
    try { ({ id } = await send(body)) }
    catch (error) { working = false; refused(error); draw(); return focus(root.querySelector('.say.is-alert')) }
    try { await refresh('state', 'library') } catch {}
    ctx.go(`/ideas/${id}`); notice(text)
  }
  const state = item => item.resolved ? 'Resolved' : { active: '', saved: 'Saved', dismissed: 'Dismissed', implemented: 'Implemented' }[item.decision]
  const choice = item => h('li', h('label.tick', h('input.box', { type: 'radio', name: 'target', checked: chosen?.id === item.id, 'data-keep': item.id, onchange: () => { chosen = item; open = false; look(); draw() } }), h('span.strong', item.title), h('span.aside', state(item)), h('span.more-text', item.gapLine)))
  const option = (name, text, control) => h('li', h('h3', name), h('p', text), control)
  // The server lists what differs. Evidence that both have is shown as well, so nothing is left out of the comparison.
  const pairs = () => {
    const same = one.evidence.filter(fresh => !found.changes.some(change => change.id === fresh.id) && chosen.evidence.some(old => old.id === fresh.id && old.text.toLowerCase() === fresh.text.toLowerCase())).map(({ id, text }) => ({ id, before: text, after: text, repeated: true }))
    const place = change => { const index = one.evidence.findIndex(item => item.id === change.id); return index >= 0 ? index : TEXTS.includes(change.id) ? 99 + TEXTS.indexOf(change.id) : 98 }
    return [...same, ...found.changes].sort((a, b) => place(a) - place(b))
  }
  const difference = change => h('div.diff', { class: change.repeated ? 'is-same' : change.after && 'is-new' }, h('div', h('p.label', `${cite(change.id)}, now`), change.before ? h('p', change.before) : h('p.none', 'Not in your idea')),
    h('div', h('p.label', change.repeated ? 'New result, the same again' : !change.after ? 'New result' : change.before ? 'New result, changed' : 'New result, new evidence'), change.after ? h('p', change.after) : h('p.none', 'Not in the new result')))
  const outcome = () => {
    if (chosen.resolved) return `You marked the gap of this idea as closed${chosen.checks[0].source ? `: ${chosen.checks[0].source}` : ''}. Joining the two does not bring it back to Home.`
    return { dismissed: 'You dismissed this idea. Joining the two does not bring it back to Home.', implemented: 'You marked this idea as implemented. Joining the two does not bring it back to Home.' }[chosen.decision]
  }
  const draw = () => {
    const only = found && !found.can_advance, off = working || over || !found, news = found?.changes.some(change => change.after && !change.repeated && !TEXTS.includes(change.id))
    redraw(root, page({ crumb: back('New results', '/updates'), title: one.title, kind: 'is-idea is-compare-page', note: [h('span', 'New result, ', time(one.recorded, at)), h('span.named', badge(one.from), one.from.topic ?? one.from.name)] },
      trouble && say(trouble, { kind: 'alert', actions: button('Look again', () => ctx.reload()) }),
      h('div.columns', h('div.column-main',
        h('div.card.case.is-two', h('section', h('h2', 'What it proposes'), h('p', one.proposal)), h('section.is-gap', h('h2', 'The gap it names'), h('p', one.gap))),
        open ? card('Which idea does it look like?', { note: number(list.length), foot: !whole && act(`Show all ${list.length} ideas`, () => { whole = true; draw(); root.querySelectorAll('.options .box')[CHOICES].focus() }) }, h('ul.ticks.options', (whole ? list : list.slice(0, CHOICES)).map(choice)), chosen && h('div.card-pad.is-line.row-btns', button('Compare', () => { open = false; draw(); if (!found) look() }, { kind: 'main' })))
          : card('Compared with your idea', { more: list.length > 1 && button('Choose another idea', () => { open = true; whole ||= list.indexOf(chosen) >= CHOICES; draw(); root.querySelector('.options .box:checked')?.focus() }, { kind: 'slim', disabled: over || working }) },
            h('div.chosen', h('p.strong', chosen.title), h('p.small.faint', `Revision ${chosen.revision}, ${count(chosen.evidence.length, 'item')} of evidence`), state(chosen) && h('span.state', state(chosen))),
            found ? h('div.diffs', pairs().map(difference)) : trouble ? null : h('div.card-pad.is-line', h('p.busy', { role: 'status' }, 'Comparing')))),
      h('aside.column-side', { 'aria-label': 'Your decision' },
        card('What should happen?', { kind: 'choices' }, !open && outcome() && h('p.card-text.is-note', icon('info'), h('span', outcome())), h('ol',
          !open && option('Update evidence', !only ? 'Your idea takes the text and evidence of the new result as a new revision. Your decision stays.' : news ? 'Not available, because your idea has a newer check than this result.' : 'Not available, because the new result repeats evidence that you already have.', button('Update evidence', () => settle({ action: 'same', ...about(), advance: true }, 'The evidence was added. See What changed.'), { kind: only ? '' : 'main', disabled: off || only })),
          !open && option('Link only', 'Remember that they are the same. Your idea does not change.', button('Link only', () => settle({ action: 'same', ...about(), advance: false }, 'The two are linked. Your idea did not change.'), { disabled: off, kind: only ? 'main' : '' })),
          option('Separate idea', 'They are different. The new result becomes its own idea.', button('Separate idea', () => settle({ action: 'separate' }, 'It is now its own idea.'), { disabled: working || over, kind: open && !chosen ? 'main' : '' })),
          option('Not now', 'It keeps waiting under New results.', go('Not now', '/', { keep: 'later' }))))))))
  }
  ctx.changed = async () => {
    await refresh('library')
    if (!ctx.active() || working) return
    if (!store.library.pending.some(raw => raw.snapshot === one.snapshot)) return ctx.reload()
    const before = chosen; list = all(); chosen = before && list.find(item => item.id === before.id)
    if (before && !chosen) return ctx.reload()
    if (!before || !moved(before, chosen)) return
    over = false; trouble = null
    if (!open) look()
    draw(); notice('This idea changed in another window. The comparison now uses the latest version.')
  }
  draw(); if (chosen) look()
  return root
}
