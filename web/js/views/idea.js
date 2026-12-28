import { h, put, button, go, act, outside, tabs, back, icon, badge, kind, page, card, empty, said, mark, facts, time, say, dialog, field, notice, copy, focus, redraw } from '../ui.js'
import { approve } from '../api.js'
import { need, refresh, store } from '../state.js'
import { idea, open, waits, gone, moved, target, cite, TEXTS, DECIDED } from '../model.js'
import { decide, fresh } from '../decide.js'
import { when, at as on, weight, mid } from '../format.js'
import { origin } from '../draft.js'

export const section = 'ideas'
export const title = data => data?.item?.title ?? 'Idea'
const at = (id, page = '') => `/ideas/${encodeURIComponent(id)}${page}`

const PAGES = ['changes', 'history']
export const load = async ({ params }) => {
  if (params.page && !PAGES.includes(params.page)) throw Object.assign(new Error('page'), { status: 404, what: '' })
  await need('library', 'projects')
  const all = store.library.ideas.map(raw => idea(raw, store.library.projects))
  let item = all.find(one => one.id === params.id)
  // An ID that was linked to another idea opens that idea.
  if (!item) { const target = store.library.ideas.find(raw => raw.linked?.includes(params.id)); if (target) return { move: at(target.id, params.page ? `/${params.page}` : '') } }
  if (!item && store.library.pending.some(raw => raw.snapshot === params.id)) return { move: `/updates/${encodeURIComponent(params.id)}` }
  if (!item) throw Object.assign(new Error('idea'), { status: 404, what: 'idea' })
  // Previous and next follow the list that the idea was opened from. A decided idea leaves that list, except in the lists of decided ideas.
  const listed = origin.ids.includes(item.id) && origin.ids.map(id => all.find(one => one.id === id)).filter(Boolean)
  return { item, list: listed ? listed.filter(one => one === item || origin.href.startsWith('/library/') || !gone(one)) : open(all).filter(one => one === item || waits(one)), page: params.page }
}

// Long text is cut to six lines with a button, so the page stays readable.
const cut = (text, quote) => {
  const body = h('p.text', mark(text, quote))
  if (weight(text) <= 420) return body
  body.classList.add('is-cut')
  const more = act('Show all', () => { const full = body.classList.toggle('is-cut'); more.textContent = full ? 'Show all' : 'Show less'; more.setAttribute('aria-expanded', String(!full)) }, { 'aria-expanded': 'false', 'data-keep': `all-${text.slice(0, 20)}` })
  return [body, more]
}
const proof = (source, item) => h('li.proof', h('div.proof-head', h('h3', item.local && source.quote === source.label ? mark(source.label, source.quote) : source.label), source.url && outside(source.kind === 'report' ? 'Open the report' : 'Open the file', source.url)),
  h('blockquote', cut(source.text, source.quote)), h('p.proof-foot', said(item.example ? 'report' : source.kind), h('span', source.where), source.date && time(source.date, value => mid(when(value).split(',')[0]))))

// The content of one idea. A Discover candidate and the example use it as well.
// The need, what exists and what is missing stand together, so one look is enough. The evidence follows.
export const story = (item, { mine, below, side }) => {
  const known = item.need.replace(/[.]$/, '') === item.needLine
  return h('div.columns', h('div.column-main',
    h('p.proposal', { class: weight(item.proposal) > 320 && 'is-long' }, item.proposal),
    h('div.card.case',
      h('section.case-need', h('h2', item.local ? 'Possible need' : 'The need'), h('p.case-line', item.local ? item.need : item.needLine), !item.local && !known && cut(item.need), h('p.has-it', icon('users'), h('span', h('span.faint', item.local ? 'Intended for: ' : 'Who has it: '), item.audience || h('span.faint', 'Not recorded')))),
      item.local ? h('section', h('h2', item.check?.source ? 'Your comparison' : 'What to compare'), h('p.case-line', item.check?.source || item.alternative.name), cut(item.check?.observation || item.alternative.does), !item.check?.source && item.alternative.comparison?.quote === item.alternative.does && h('p', outside('Open the passage source', item.evidence.find(e => e.id === item.alternative.comparison.id).url)))
        : h('section', h('h2', 'Closest existing solution'), h('p.case-line', item.alternative.name), cut(item.alternative.does), item.alternative.url && h('p', outside('Link from the agent, not checked', item.alternative.url)), h('div.case-foot', below ?? said('claim'))),
      h('section.is-gap', h('h2', item.resolved ? 'The gap was here' : item.local ? 'Question to test' : item.check?.kind === 'solved' ? 'The gap it named' : 'The gap that remains'), h('p.case-line', item.local ? item.gap : item.gapLine), item.local || item.gap.replace(/[.]$/, '') === item.gapLine ? null : cut(item.gap), h('div.case-foot', mine))),
    card('Evidence', { note: String(item.evidence.length) }, h('ol.proofs', { 'aria-label': 'Evidence' }, item.evidence.map(source => proof(source, item))))),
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
      (just || state) && h('span.decided', { role: 'status' }, h('span.state', icon(state?.[0] ?? 'check', 14), h('span', just ? DECIDED[just] : [state[1], ' ', item.decided ? time(item.decided, on) : 'on a date that was not recorded'])), just && act('Undo', () => run('undo')))]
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
        from.github && ['Commit', commit(from.github)],
        item.local ? ['Origin', 'Local rule match'] : ['Returned by', item.agent ? agentName(item.agent) : h('span.faint', 'Agent not recorded')],
        [item.local ? 'Checked' : 'Returned', time(item.received)],
        ['Record', [h('span.mono', item.id.slice(0, 12)), `, revision ${item.revision}`]]])),
      card('Decisions', { more: item.history.length > 3 && h('a.link', { href: at(item.id, '/history'), 'data-keep': 'history' }, 'See all') },
        item.history.length ? h('ol.trace', item.history.slice(0, 3).map((entry, index) => h('li', h('span', chose(item, index)), h('span.faint', entry.decided_at ? time(entry.decided_at, on) : 'Date not recorded')))) : h('p.card-text', 'No decision yet.')),
      card('Agent notes', {}, item.notes.length ? h('ul.notes', item.notes.map(note => h('li', h('p', note.observation), h('p.small.faint', note.source, ', ', time(note.received, on)), said('claim')))) : h('p.card-text', 'Your agent can look for a reason why this idea is wrong or already solved.'),
        h('div.card-pad.row-btns', go('Ask an agent to check this', `/runs/new?idea=${encodeURIComponent(item.id)}`, { glyph: 'agent', keep: 'ask' }))),
      h('p.after-cards', act('Copy as JSON', event => copy(JSON.stringify(item.raw, null, 2), event.currentTarget)))]
  }
  const draw = (into = put) => {
    const mine = item.resolved ? [said('you'), h('p', `Closed by: ${item.checks[0].source}`, h('span.faint', ', ', time(item.checks[0].checked, on))), h('p', act('Reopen the gap', () => upstream()))]
      : [item.check?.kind === 'supported' && [said('you'), !item.local && [h('p', item.check.observation), h('p.small.faint', item.check.source, ', ', time(item.check.at, on))]], h('p', act('Mark the gap as closed', () => upstream()))]
    const body = tab === 'changes' ? changes(item) : tab === 'history' ? history(item, () => run('undo'))
      : story(item, { mine, side: side(), below: item.kind === 'discover' && item.alternative.comparison ? [said('report'), h('blockquote', h('p.text', h('mark', item.alternative.comparison.quote)))] : null })
    into(root, page(head(), body))
  }
  // The dialog acts on the idea as it shows it. If another window changed it, the person sees the new one first.
  const upstream = () => {
    let seen = item, confirm
    const closed = item.resolved, gap = h('p.soft', seen.gap), problem = h('div', { role: 'alert' })
    const input = h('input.input', { type: 'text', autocomplete: 'off', placeholder: 'For example: KeyWatch 2.4 release notes', onkeydown: event => { if (event.key === 'Enter' && !event.isComposing) { event.preventDefault(); confirm.click() } } })
    const source = field('Which release or document closes the gap?', input, 'NeedHound saves the name and does not open it.')
    const wrong = text => { if (!closed) return source.wrong(text); put(problem, say(text, { kind: 'alert' })); focus(problem.firstChild) }
    const save = async close => {
      const text = input.value.trim()
      if (!closed && !text) return wrong('Name the release or document.')
      if (!closed && weight(text) > 160) return wrong(`Shorten this to 160 bytes. It has ${weight(text)}.`)
      try {
        await approve('/library/check-gap', { target: target(seen), version: seen.checks[0]?.version ?? 0, source: closed ? null : text })
      } catch (error) {
        if (error.code !== 'stale') return wrong(`Not saved. ${error.message.replace(' Nothing was saved.', '')}`)
        await refresh('state', 'library')
        const next = fresh(seen.id)
        if (!next) { close(); return ctx.reload() }
        item = seen = next; just = null; draw(); put(gap, seen.gap)
        if (seen.resolved === closed) return wrong(closed ? 'This idea changed in another window. Check it, then press the button again.' : 'This idea changed in another window. Your text is still here. Check the idea, then press the button again.')
        confirm.disabled = true
        return wrong(closed ? 'Another window already reopened this gap.' : `Another window already closed this gap: ${seen.checks[0].source}. Your text was not saved.`)
      }
      close()
      try { await refresh('state', 'library') } catch (error) { if (error.code !== 'lost' && error.code !== 'session') notice(`The gap was saved, but this screen could not load it. ${error.message}`, { kind: 'alert' }); return }
      item = fresh(seen.id) ?? item; draw(); focus(root.querySelector('h1'))
      notice(closed ? (gone(item) ? 'The gap is open again. Your decision did not change.' : 'The gap is open again, and so is the idea.') : 'The idea moved to Resolved. Your decision did not change.')
    }
    dialog(closed ? 'Reopen the gap?' : 'Does another tool close this gap now?', close => [
      gap,
      !closed && h('p', 'If it does, the idea leaves the ideas to decide and moves to Resolved. You can reopen the gap later.'),
      closed ? [h('p', gone({ ...seen, resolved: false }) ? 'The idea stays in its list with your decision. The earlier check stays in its history.' : 'The idea returns to your open ideas. The earlier check stays in its history.'), problem] : source,
      item.checks.length > 0 && h('section', h('h3.label', 'Earlier checks'), h('ul.notes', item.checks.map(check => h('li', check.source ? `Closed by ${check.source}` : 'Gap reopened', h('span.small.faint', ', ', time(check.checked, on)))))),
      h('div.row-btns', confirm = button(closed ? 'Reopen the gap' : 'Mark as closed', () => save(close), { kind: 'main' }), button('Cancel', () => close(), { kind: 'quiet' }))])
  }
  ctx.changed = async () => {
    await refresh('library')
    if (!ctx.active()) return
    const next = fresh(item.id)
    if (!next) return ctx.reload()
    const other = moved(item, next), noted = next.notes.length > item.notes.length
    if (!other && !noted) return
    item = next; if (other) just = null
    draw(redraw)
    notice(other ? 'This idea changed in another window. It now shows the latest version.' : 'An agent added a note to this idea.')
  }
  ctx.keys = { Escape: () => ctx.go(origin.href, { back: true }) }
  draw()
  return root
}

const onlyRepeated = changes => changes.some(change => change.repeated) && !changes.some(change => change.after && !change.repeated && !TEXTS.includes(change.id))
const changes = item => !item.updates.length ? h('section.card', empty('history', 'No updates yet', 'When a later result adds evidence to this idea, the difference appears here.'))
  : h('div.stack-cards', item.updates.map(update => card(time(update.date, value => when(value).split(',')[0]), { note: `Revision ${update.revision}${onlyRepeated(update.changes) ? '. Only repeated evidence' : ''}` }, update.changes.map(change => h('div.diff',
    h('div', h('p.label', `${cite(change.id)}, before`), change.before ? h('p', change.before) : h('p.none', 'Not in the earlier revision')),
    h('div', h('p.label', change.repeated ? 'After, the same evidence again' : 'After'), change.after ? h('p', change.after) : h('p.none', 'Removed')))))))

const history = (item, undo) => !item.history.length ? h('section.card', empty('history', 'No decision yet', 'Save, dismiss or mark the idea as implemented with the buttons above.'))
  : card('Every decision, newest first', {}, h('ol.ledger', item.history.map((entry, index) => h('li.entry.is-decision', h('p.strong', chose(item, index)), h('p.faint', entry.decided_at ? time(entry.decided_at) : 'Date not recorded'), h('div.entry-act', index === 0 && entry.decided_at && button('Undo', undo, { kind: 'slim', glyph: 'undo' }), index === 0 && !entry.decided_at && h('p.small.faint', 'An earlier version of NeedHound set this without a date, so it cannot be undone.'))))))
