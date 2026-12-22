import { h, put, button, go, act, back, badge, time, say, notice, redraw, focus } from '../ui.js'
import { prepare } from '../api.js'
import { need, refresh, store } from '../state.js'
import { idea, kindOf } from '../model.js'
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
    put(root, back('Home', '/'), h('div.head', h('h1', { tabindex: -1 }, list.length ? 'New results to compare' : 'Nothing to compare'), h('p.lead', list.length ? 'Each looks like an idea you already have. Compare them, then keep them apart or join them.' : 'When a new result looks like an idea you have, it waits here for you.')),
      gone && say('That result was already reviewed, here or in another window.'),
      list.length ? h('ul.ledger', list.map(one => h('li.entry', h('div.entry-name', badge(one.from), h('div', h('p.entry-title', one.title), h('p.small.faint', `${one.from.name}, `, time(one.recorded, at)))), h('p.soft', one.gapLine), h('div.entry-act', go('Compare', `/updates/${one.snapshot}`, { kind: list.length === 1 ? 'main slim' : 'slim', 'aria-label': `Compare ${one.title}` }))))) : h('div.row-btns', go('Go to Home', '/', { kind: 'main' }))) }
  ctx.changed = async () => { await refresh('library'); draw() }
  draw()
  return root
}

const words = text => new Set(text.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(word => word.length > 3))
const alike = (one, two) => { const a = words(`${one.title} ${one.gap}`), b = words(`${two.title} ${two.gap}`); return [...a].filter(word => b.has(word)).length }
const compare = (one, ctx) => {
  const root = h('div.fill')
  const all = () => store.library.ideas.map(raw => idea(raw, store.library.projects)).filter(item => one.kind === 'project' ? item.from.id === one.from.id : item.kind === 'discover').sort((a, b) => alike(one, b) - alike(one, a))
  let list = all(), target = list.length === 1 || (list[0] && alike(one, list[0]) > 1 && alike(one, list[0]) > (list[1] ? alike(one, list[1]) : 0)) ? list[0] : null, found = null, trouble = null, working = false, open = !target, turn = 0
  const send = body => prepare(`/library/review/${one.snapshot}`, body)
  const about = () => ({ target: target.id, gap_version: target.checks[0]?.version ?? 0 })
  const look = async () => { const mine = ++turn; found = null; try { const next = await send({ action: 'compare', ...about() }); if (mine !== turn) return; found = next; trouble = null } catch (error) { if (mine !== turn) return; trouble = error.code === 'stale' ? 'This result or idea changed in another window. Nothing was saved.' : error.message } draw() }
  const settle = async (body, text) => {
    working = true; draw()
    try { const { id } = await send(body); await refresh('state', 'library'); ctx.go(`/ideas/${id}`); notice(text) }
    catch (error) { working = false; trouble = error.code === 'stale' ? 'This result or idea changed in another window. Nothing was saved.' : `Nothing was saved. ${error.message}`; draw(); focus(root.querySelector('.say.is-alert')) }
  }
  const choice = item => h('li', h('label.tick', h('input.box', { type: 'radio', name: 'target', checked: target?.id === item.id, 'data-keep': item.id, onchange: () => { target = item; open = false; look(); draw() } }), h('span.strong', item.title), h('span.aside', { active: '', saved: 'Saved', dismissed: 'Dismissed', implemented: 'Implemented' }[item.decision]), h('span.more-text', item.gapLine)))
  const option = (name, text, control) => h('li', h('div', h('p.strong', name), h('p.soft', text)), control)
  const draw = () => {
    const only = found && !found.can_advance, off = working || !found
    redraw(root, h('div.split.compare', h('aside', back('New results', '/updates'), h('div.stack', h('p.label', 'New result, ', time(one.recorded, at)), h('h1.compare-title', { tabindex: -1 }, one.title), h('p.named', badge(one.from), one.from.name)),
        h('section', h('h2.label', 'The gap it names'), h('p', one.gap)), h('section', h('h2.label', 'What it proposes'), h('p', one.proposal))),
      h('div.wide', trouble && say(trouble, { kind: 'alert', actions: button('Look again', () => ctx.reload()) }),
        h('section', h('h2', open ? 'Which idea does it look like?' : 'Compared with your idea'), open ? [h('ul.ticks.boxed', list.map(choice)), target && h('div.row-btns.after-list', button('Compare', () => { open = false; draw(); if (!found) look() }, { kind: 'main' }))] : h('div.boxed.chosen', h('div', h('p.strong', target.title), h('p.small.faint', `Revision ${target.revision}, ${count(target.evidence.length, 'item')} of evidence`)), list.length > 1 && button('Choose another idea', () => { open = true; draw(); root.querySelector('.boxed .box:checked')?.focus() }, { kind: 'slim' }))),
        !open && h('section.part', found ? found.changes.map(change => h('div.diff', h('div', h('p.label', `${change.id}, now`), change.before ? h('p', change.before) : h('p.none', 'Not in your idea')), h('div', h('p.label', change.repeated ? 'New result, the same again' : change.before ? 'New result, changed' : 'New result, new evidence'), h('p', change.after)))) : trouble ? null : h('p.busy', 'Comparing')),
        !open && target.decision !== 'active' && target.decision !== 'saved' && say(`You ${target.decision === 'dismissed' ? 'dismissed this idea' : 'marked this idea as implemented'}. Joining the two does not bring it back to Home.`),
        h('section.part', h('h2', 'What should happen?'), h('ul.settings',
          !open && option('Update evidence', only ? 'Not available, because the new result repeats evidence that you already have.' : 'Add the new evidence to your idea as a new revision. Your decision stays.', button('Update evidence', () => settle({ action: 'same', ...about(), advance: true }, 'The evidence was added. See What changed.'), { kind: only ? '' : 'main', disabled: off || only })),
          !open && option('Link only', 'Remember that they are the same. Your idea does not change.', button('Link only', () => settle({ action: 'same', ...about(), advance: false }, 'The two are linked. Your idea did not change.'), { disabled: off, kind: only ? 'main' : '' })),
          option('Separate idea', 'They are different. The new result becomes its own idea on Home.', button('Separate idea', () => settle({ action: 'separate' }, 'It is now its own idea.'), { disabled: working, kind: open && !target ? 'main' : '' })),
          option('Not now', 'It keeps waiting under New results.', go('Not now', '/', { keep: 'later' })))))))
  }
  ctx.changed = async () => { await refresh('library'); if (!store.library.pending.some(raw => raw.snapshot === one.snapshot)) ctx.reload() }
  draw(); if (target) look()
  return root
}
