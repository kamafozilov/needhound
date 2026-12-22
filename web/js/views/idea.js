import { h, put, button, go, act, outside, tabs, back, icon, badge, kind, page, card, empty, said, mark, facts, time, dialog, field, notice, copy, focus } from '../ui.js'
import { approve } from '../api.js'
import { need, refresh, store } from '../state.js'
import { idea, open, kindOf, DECIDED } from '../model.js'
import { decide, fresh } from '../decide.js'
import { when, at as on, weight, mid } from '../format.js'
import { origin } from '../draft.js'

export const section = 'ideas'
export const title = data => data?.item?.title ?? 'Idea'
const at = (id, page = '') => `/ideas/${encodeURIComponent(id)}${page}`

export const load = async ({ params }) => {
  await need('library', 'projects')
  const all = store.library.ideas.map(raw => idea(raw, store.library.projects))
  let item = all.find(one => one.id === params.id)
  // An ID that was linked to another idea opens that idea.
  if (!item) { const target = store.library.ideas.find(raw => raw.linked?.includes(params.id)); if (target) return { move: at(target.id, params.page ? `/${params.page}` : '') } }
  if (!item) throw Object.assign(new Error('idea'), { status: 404, what: 'idea' })
  // Previous and next follow the list that the idea was opened from.
  const list = origin.ids.includes(item.id) ? origin.ids.map(id => all.find(one => one.id === id)).filter(Boolean) : open(all)
  return { item, list, page: params.page }
}

// Long text is cut to six lines with a button, so the page stays readable.
const cut = (text, quote) => {
  const body = h('p.text', mark(text, quote))
  if (weight(text) <= 420) return body
  body.classList.add('is-cut')
  const more = act('Show all', () => { const full = body.classList.toggle('is-cut'); more.textContent = full ? 'Show all' : 'Show less'; more.setAttribute('aria-expanded', String(!full)) }, { 'aria-expanded': 'false', 'data-keep': `all-${text.slice(0, 20)}` })
  return [body, more]
}
const proof = (source, item) => h('li.proof', h('div.proof-head', h('h3', source.label), source.url && outside(source.kind === 'report' ? 'Open the report' : 'Open the file', source.url)),
  h('blockquote', cut(source.text, source.quote)), h('p.proof-foot', said(item.example ? 'report' : source.kind), h('span', source.where), source.date && time(source.date, value => mid(when(value).split(',')[0]))))

// The content of one idea. A Discover candidate and the example use it as well.
export const story = (item, { mine, below, side }) => {
  const known = item.need.replace(/[.]$/, '') === item.needLine
  return h('div.columns', h('div.column-main',
    h('p.proposal', { class: weight(item.proposal) > 320 && 'is-long' }, item.proposal),
    card('The need', {}, h('div.card-pad.need', h('p.need-line', item.needLine), !known && cut(item.need), h('p.has-it', icon('users'), h('span', h('span.faint', 'Who has it: '), item.audience || h('span.faint', 'Not recorded'))))),
    card('Evidence', { note: String(item.evidence.length) }, h('ol.proofs', { 'aria-label': 'Evidence' }, item.evidence.map(source => proof(source, item)))),
    h('div.card.versus',
      h('section', h('h2', 'Closest existing solution'), h('p.versus-name', item.alternative.name), cut(item.alternative.does), item.alternative.url && h('p', outside('Link from the agent, not checked', item.alternative.url)), h('div.versus-foot', below ?? said('claim'))),
      h('section.is-gap', h('h2', item.resolved ? 'The gap was here' : item.check?.kind === 'solved' ? 'The gap it named' : 'The gap that remains'), h('p.versus-name', item.gapLine), item.gap.replace(/[.]$/, '') === item.gapLine ? null : cut(item.gap), h('div.versus-foot', mine)))),
  h('aside.column-side', { 'aria-label': 'About this idea' }, side))
}
const commit = github => github && h('span.mono', github.commit.slice(0, 7))
const STATUS = { saved: ['bookmark!', 'Saved'], dismissed: ['dismiss', 'Dismissed'], implemented: ['built', 'Implemented'] }
const CHOSE = { saved: 'Saved', dismissed: 'Dismissed', implemented: 'Marked as implemented' }
const chose = (item, index) => CHOSE[item.history[index].state] ?? (item.history[index + 1]?.state === 'saved' ? 'Removed from Saved' : item.history[index + 1] ? 'Restored' : 'Not saved')

const agentName = agent => ({ claude: 'Claude Code', codex: 'Codex', other: 'Another MCP client' })[agent?.name ?? agent] ?? agent?.name ?? agent


export const render = (data, ctx) => {
  if (data.move) { ctx.go(data.move, { replace: true }); return h('div') }
  let { item, list, page: tab } = data, just = null
  // Back in the list, the row after a decided idea is the current one.
  const gone = one => one.resolved || !['active', 'saved'].includes(one.decision)
  const place = () => { const index = list.findIndex(one => one.id === item.id); origin.last = gone(item) ? (list[index + 1] ?? list[index - 1])?.id : item.id }
  place()
  const root = h('div.fill')
  const run = async action => {
    const { item: next, error } = await decide(item, action, () => root.isConnected && run(action))
    if (next) item = next
    place()
    just = error || action === 'undo' ? null : action
    draw()
    root.querySelector('.decide button, .decided button')?.focus({ preventScroll: true })
    if (!error && action === 'undo') notice('Undone.')
  }
  const decision = () => item.decision === 'dismissed' || item.decision === 'implemented' ? button('Restore', () => run('restore'), { glyph: 'undo' })
    : [item.decision === 'saved' ? button('Remove from Saved', () => run('unsave'), { glyph: 'bookmark!' }) : button('Save', () => run('save'), { kind: 'main', glyph: 'bookmark' }), button('Dismiss', () => run('dismiss'), { glyph: 'dismiss' }), button('Mark as implemented', () => run('implement'), { glyph: 'built' })]
  const status = () => {
    const state = STATUS[item.decision]
    return [item.resolved && h('span.state.is-good', icon('done', 14), h('span', 'Resolved ', time(item.checks[0].checked, on))),
      (just || state) && h('span.decided', { role: 'status' }, h('span.state', icon(state?.[0] ?? 'check', 14), h('span', just ? DECIDED[just] : [state[1], ' ', time(item.decided, on)])), just && act('Undo', () => run('undo')))]
  }
  const head = () => {
    const index = list.findIndex(one => one.id === item.id), before = list[index - 1], after = list[index + 1], { from } = item
    const walk = (glyph, name, target) => target ? h('a.btn.icon.slim', { href: at(target.id), 'aria-label': `${name}: ${target.title}`, title: name, 'data-keep': name }, icon(glyph)) : h('button.btn.icon.slim', { type: 'button', disabled: true, 'aria-label': name }, icon(glyph))
    return { crumb: back(origin.name, origin.href), aside: index >= 0 && list.length > 1 && h('div.walk', h('span.nums', `${index + 1} of ${list.length}`), walk('up', 'Previous idea', before), walk('down', 'Next idea', after)),
      title: item.title, acts: h('div.decide', decision()), kind: 'is-idea',
      note: [kind(item), h('a.named', { href: item.kind === 'discover' ? `/discover/${encodeURIComponent(from.topic)}` : `/projects/${from.id}` }, badge(from), h('span.clip', from.topic ?? from.name)), status()],
      tabs: tabs('Idea', [[at(item.id), 'Overview'], [at(item.id, '/changes'), 'What changed', item.updates.length], [at(item.id, '/history'), 'Decisions', item.history.length]], at(item.id, tab ? `/${tab}` : '')) }
  }
  const side = () => {
    const { from } = item
    return [card('Details', {}, facts([
        ['Type', kindOf(item) ?? h('span.faint', 'Not recorded')],
        item.kind === 'discover' ? ['Topic', from.topic] : ['Project', from.name],
        from.github && ['Commit', commit(from.github)],
        ['Returned by', item.agent ? agentName(item.agent) : h('span.faint', 'Agent not recorded')],
        ['Returned', time(item.received, on)],
        ['Record', [h('span.mono', item.id.slice(0, 12)), `, revision ${item.revision}`]]])),
      card('Decisions', { more: item.history.length > 3 && h('a.link', { href: at(item.id, '/history'), 'data-keep': 'history' }, 'See all') },
        item.history.length ? h('ol.trace', item.history.slice(0, 3).map((entry, index) => h('li', h('span', chose(item, index)), h('span.faint', entry.decided_at ? time(entry.decided_at, on) : 'Date not recorded')))) : h('p.card-text', 'No decision yet.')),
      card('Agent notes', {}, item.notes.length ? h('ul.notes', item.notes.map(note => h('li', h('p', note.observation), h('p.small.faint', note.source, ', ', time(note.received, on)), said('claim')))) : h('p.card-text', 'Your agent can look for a reason why this idea is wrong or already solved.'),
        h('div.card-pad.row-btns', go('Ask an agent to check this', `/runs/new?idea=${encodeURIComponent(item.id)}`, { glyph: 'agent', keep: 'ask' }))),
      h('p.after-cards', act('Copy as JSON', event => copy(JSON.stringify(item.raw, null, 2), event.currentTarget)))]
  }
  const draw = () => {
    const mine = item.resolved ? [said('you'), h('p', `Closed by: ${item.checks[0].source}`, h('span.faint', ', ', time(item.checks[0].checked, on))), h('p', act('Reopen the gap', () => upstream(true)))]
      : [item.check?.kind === 'supported' && [said('you'), h('p', item.check.observation), h('p.small.faint', item.check.source, ', ', time(item.check.at, on))], h('p', act('Mark the gap as closed', () => upstream(false)))]
    const body = tab === 'changes' ? changes(item) : tab === 'history' ? history(item, () => run('undo'))
      : story(item, { mine, side: side(), below: item.kind === 'discover' && item.alternative.comparison ? [said('report'), h('blockquote', h('p.text', item.alternative.comparison.quote))] : null })
    put(root, page(head(), body))
  }
  const upstream = closed => {
    const input = h('input.input', { type: 'text', autocomplete: 'off', placeholder: 'For example: KeyWatch 2.4 release notes' })
    const source = field('Which release or document closes the gap?', input, 'NeedHound saves the name and does not open it.')
    const save = async close => {
      const text = input.value.trim()
      if (!closed && !text) return source.wrong('Name the release or document.')
      if (!closed && weight(text) > 160) return source.wrong(`Shorten this to 160 bytes. It has ${weight(text)}.`)
      try {
        await approve('/library/check-gap', { target: { idea_id: item.id, revision: item.revision, project_id: item.raw.project_id ?? null, decision_version: item.version }, version: item.checks[0]?.version ?? 0, source: closed ? null : text })
        await refresh('state', 'library'); item = fresh(item.id); close(); draw(); focus(root.querySelector('h1'))
        notice(closed ? 'The gap is open again, and so is the idea.' : 'The idea moved to Resolved. Your decision did not change.')
      } catch (error) {
        if (error.code === 'stale') { await refresh('state', 'library'); item = fresh(item.id); draw(); source.wrong('This idea changed in another window. Your text is still here. Check the idea, then press the button again.') } else source.wrong(`Not saved. ${error.message}`)
      }
    }
    dialog(closed ? 'Reopen the gap?' : 'Does another tool close this gap now?', close => [
      h('p.soft', item.gap),
      !closed && h('p', 'If it does, the idea leaves the ideas to decide and moves to Resolved. You can reopen the gap later.'),
      closed ? h('p', 'The idea returns to your open ideas. The earlier check stays in its history.') : source,
      item.checks.length > 0 && h('section', h('h3.label', 'Earlier checks'), h('ul.notes', item.checks.map(check => h('li', check.source ? `Closed by ${check.source}` : 'Gap reopened', h('span.small.faint', ', ', time(check.checked, on)))))),
      h('div.row-btns', button(closed ? 'Reopen the gap' : 'Mark as closed', () => save(close), { kind: 'main' }), button('Cancel', () => close(), { kind: 'quiet' }))])
  }
  ctx.changed = async () => { await refresh('library'); const next = fresh(item.id); if (!next) return ctx.reload(); if (next.version !== item.version || next.revision !== item.revision) { item = next; just = null; draw(); notice('This idea changed in another window. It now shows the latest version.') } }
  ctx.keys = { Escape: () => ctx.go(origin.href, { back: true }) }
  draw()
  return root
}

const changes = item => !item.updates.length ? h('section.card', empty('history', 'No updates yet', 'When a later result adds evidence to this idea, the difference appears here.'))
  : h('div.stack-cards', item.updates.map(update => card(time(update.date, value => when(value).split(',')[0]), { note: `Revision ${update.revision}${update.changes.every(change => change.repeated) ? ', only repeated evidence' : ''}` }, update.changes.map(change => h('div.diff',
    h('div', h('p.label', `${change.id}, before`), change.before ? h('p', change.before) : h('p.none', 'Not in the earlier revision')),
    h('div', h('p.label', change.repeated ? 'After, the same evidence again' : 'After'), change.after ? h('p', change.after) : h('p.none', 'Removed')))))))

const history = (item, undo) => !item.history.length ? h('section.card', empty('history', 'No decision yet', 'Save, dismiss or mark the idea as implemented with the buttons above.'))
  : card('Every decision, newest first', {}, h('ol.ledger', item.history.map((entry, index) => h('li.entry.is-decision', h('p.strong', chose(item, index)), h('p.faint', entry.decided_at ? time(entry.decided_at) : 'Date not recorded'), h('div.entry-act', index === 0 && entry.decided_at && button('Undo', undo, { kind: 'slim', glyph: 'undo' }), index === 0 && !entry.decided_at && h('p.small.faint', 'An earlier version of NeedHound set this without a date, so it cannot be undone.'))))))
