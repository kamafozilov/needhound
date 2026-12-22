import { h, put, button, go, act, back, badge, time, say, notice, redraw, focus } from '../ui.js'
import { prepare } from '../api.js'
import { need, refresh, store } from '../state.js'
import { idea, moved, target, cite, TEXTS } from '../model.js'
import { count, at } from '../format.js'

export const section = 'home'
export const title = data => data.one ? `Compare: ${data.one.title}` : 'New results to compare'
const shape = raw => ({ ...idea({ ...raw, id: raw.snapshot, revision: 1, history: [] }, store.library.projects), snapshot: raw.snapshot })
export const load = async ({ params }) => {
  await need('library', 'projects')
  if (!params.snapshot) return {}
  const raw = store.library.pending.find(one => one.snapshot === params.snapshot)
  return raw ? { one: shape(raw) } : { gone: true }
}
export const render = (data, ctx) => data.one ? compare(data.one, ctx) : overview(data.gone, ctx)

const overview = (gone, ctx) => {
  const root = h('div.plain.updates')
  const draw = () => { const list = store.library.pending.map(shape)
    redraw(root, back('Home', '/'), h('div.head', h('h1', { tabindex: -1 }, list.length ? 'New results to compare' : 'Nothing to compare'), h('p.lead', list.length ? 'Each looks like an idea you already have. Compare them, then keep them apart or join them.' : 'When a new result looks like an idea you have, it waits here for you.')),
      gone && say('That result was already reviewed, here or in another window.'),
      list.length ? h('ul.ledger', list.map(one => h('li.entry', h('div.entry-name', badge(one.from), h('div', h('p.entry-title', one.title), h('p.small.faint', `${one.from.topic ?? one.from.name}, `, time(one.recorded, at)))), h('p.soft', one.gapLine), h('div.entry-act', go('Compare', `/updates/${one.snapshot}`, { kind: list.length === 1 ? 'main slim' : 'slim', 'aria-label': `Compare ${one.title}` }))))) : h('div.row-btns', go('Go to Home', '/', { kind: 'main' }))) }
  ctx.changed = async () => { await refresh('library'); if (ctx.active()) draw() }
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
  const option = (name, text, control) => h('li', h('div', h('p.strong', name), h('p.soft', text)), control)
  // The server lists what differs. Evidence that both have is shown as well, so nothing is left out of the comparison.
  const pairs = () => {
    const same = one.evidence.filter(fresh => !found.changes.some(change => change.id === fresh.id) && chosen.evidence.some(old => old.id === fresh.id && old.text.toLowerCase() === fresh.text.toLowerCase())).map(({ id, text }) => ({ id, before: text, after: text, repeated: true }))
    const place = change => { const index = one.evidence.findIndex(item => item.id === change.id); return index >= 0 ? index : TEXTS.includes(change.id) ? 99 + TEXTS.indexOf(change.id) : 98 }
    return [...same, ...found.changes].sort((a, b) => place(a) - place(b))
  }
  const difference = change => h('div.diff', h('div', h('p.label', `${cite(change.id)}, now`), change.before ? h('p', change.before) : h('p.none', 'Not in your idea')),
    h('div', h('p.label', change.repeated ? 'New result, the same again' : !change.after ? 'New result' : change.before ? 'New result, changed' : 'New result, new evidence'), change.after ? h('p', change.after) : h('p.none', 'Not in the new result')))
  const outcome = () => {
    if (chosen.resolved) return `You marked the gap of this idea as closed${chosen.checks[0].source ? `: ${chosen.checks[0].source}` : ''}. Joining the two does not bring it back to Home.`
    return { dismissed: 'You dismissed this idea. Joining the two does not bring it back to Home.', implemented: 'You marked this idea as implemented. Joining the two does not bring it back to Home.' }[chosen.decision]
  }
  const draw = () => {
    const only = found && !found.can_advance, off = working || over || !found, news = found?.changes.some(change => change.after && !change.repeated && !TEXTS.includes(change.id))
    redraw(root, h('div.split.compare', h('aside', back('New results', '/updates'), h('div.stack', h('p.label', 'New result, ', time(one.recorded, at)), h('h1.compare-title', { tabindex: -1 }, one.title), h('p.named', badge(one.from), one.from.topic ?? one.from.name)),
        h('section', h('h2.label', 'The gap it names'), h('p', one.gap)), h('section', h('h2.label', 'What it proposes'), h('p', one.proposal))),
      h('div.wide', trouble && say(trouble, { kind: 'alert', actions: button('Look again', () => ctx.reload()) }),
        h('section', h('h2', open ? 'Which idea does it look like?' : 'Compared with your idea'), open ? [h('ul.ticks.boxed', (whole ? list : list.slice(0, CHOICES)).map(choice)), !whole && h('p.after-list', act(`Show all ${list.length} ideas`, () => { whole = true; draw(); root.querySelectorAll('.boxed .box')[CHOICES].focus() })), chosen && h('div.row-btns.after-list', button('Compare', () => { open = false; draw(); if (!found) look() }, { kind: 'main' }))] : h('div.boxed.chosen', h('div', h('p.strong', chosen.title), h('p.small.faint', `Revision ${chosen.revision}, ${count(chosen.evidence.length, 'item')} of evidence`)), list.length > 1 && button('Choose another idea', () => { open = true; whole ||= list.indexOf(chosen) >= CHOICES; draw(); root.querySelector('.boxed .box:checked')?.focus() }, { kind: 'slim', disabled: over || working }))),
        !open && h('section.part', found ? pairs().map(difference) : trouble ? null : h('p.busy', { role: 'status' }, 'Comparing')),
        !open && outcome() && say(outcome()),
        h('section.part', h('h2', 'What should happen?'), h('ul.settings',
          !open && option('Update evidence', !only ? 'Your idea takes the text and evidence of the new result as a new revision. Your decision stays.' : news ? 'Not available, because your idea has a newer check than this result.' : 'Not available, because the new result repeats evidence that you already have.', button('Update evidence', () => settle({ action: 'same', ...about(), advance: true }, 'The evidence was added. See What changed.'), { kind: only ? '' : 'main', disabled: off || only })),
          !open && option('Link only', 'Remember that they are the same. Your idea does not change.', button('Link only', () => settle({ action: 'same', ...about(), advance: false }, 'The two are linked. Your idea did not change.'), { disabled: off, kind: only ? 'main' : '' })),
          option('Separate idea', 'They are different. The new result becomes its own idea on Home.', button('Separate idea', () => settle({ action: 'separate' }, 'It is now its own idea.'), { disabled: working || over, kind: open && !chosen ? 'main' : '' })),
          option('Not now', 'It keeps waiting under New results.', go('Not now', '/', { keep: 'later' })))))))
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
