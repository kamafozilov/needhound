import { h, put, button, go, act, outside, tabs, back, icon, badge, tone, said, mark, facts, time, say, dialog, field, notice, copy, focus, redraw } from '../ui.js'
import { approve } from '../api.js'
import { need, refresh, store } from '../state.js'
import { idea, open, moved, target, cite, kindOf, TEXTS, DECIDED } from '../model.js'
import { decide, fresh } from '../decide.js'
import { river, remember } from './home.js'
import { rowNear, rowWater, gone } from '../rows.js'
import { when, at as on, weight, mid } from '../format.js'
import { origin } from '../draft.js'

export const section = 'home'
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
  // Previous and next follow the list that the idea was opened from. A decided idea leaves that list, except in the Library.
  const { shown, href } = origin, listed = shown?.href === href && shown.ids.includes(item.id) && shown.ids.map(id => all.find(one => one.id === id)).filter(Boolean)
  return { item, list: listed ? listed.filter(one => one === item || href.startsWith('/library/') || !gone(one)) : open(all), page: params.page }
}

// Long text is cut to six lines with a button, so the trail stays readable.
const cut = (text, quote) => {
  const body = h('p.text', mark(text, quote))
  if (weight(text) <= 340) return body
  body.classList.add('is-cut')
  const more = act('Show all', () => { const full = body.classList.toggle('is-cut'); more.textContent = full ? 'Show all' : 'Show less'; more.setAttribute('aria-expanded', String(!full)) }, { 'aria-expanded': 'false', 'data-keep': `all-${text.slice(0, 20)}` })
  return [body, more]
}
const commit = github => github && h('span.mono', github.commit.slice(0, 7))
export const evidenceStop = (source, item) => h('li.stop-at', h('span.pin', { class: source.kind !== 'report' && 'is-file', 'aria-hidden': 'true' }),
  h('h3', source.label), h('p.small.faint', source.where, source.date && [', ', time(source.date, value => mid(when(value).split(',')[0]))]), cut(source.text, source.quote),
  source.url ? h('p.src', outside(source.kind === 'report' ? 'Open the report' : 'Open the file', source.url)) : null, said(item.example ? 'report' : source.kind))

export const sign = (item, props = {}) => {
  const long = [...item.title].length
  return h('div.sign.big-sign', { class: [long > 90 ? 'is-long' : long > 44 && 'is-mid', props.class ?? 'is-on'].filter(Boolean).join(' ') }, h('h1', { tabindex: -1 }, item.title))
}
// The map of one idea. A Discover candidate and the example use it as well.
export const trail = (item, { signClass, body, below, mine }) => h('div.idea-grid', { class: tone(item.from) },
  h('section.idea-far.far', { 'aria-label': 'Idea' }, sign(item, { class: signClass }), h('div.idea-body', body)),
  h('section.idea-water.water', { 'aria-label': 'Gap' }, h('div.stones', { 'aria-hidden': 'true' }), h('h2.label', item.resolved ? 'The gap was here' : item.check?.kind === 'solved' ? 'The gap it named' : 'The gap that remains'), h('p.idea-gap', { class: weight(item.gap) > 220 && 'is-long' }, item.gap), mine),
  h('div.idea-near.near',
    h('ol.evidence', { 'aria-label': 'Evidence' }, item.evidence.map(source => evidenceStop(source, item))),
    h('div.second',
      h('section.stop-at.the-need', h('span.pin', { 'aria-hidden': 'true' }), h('h2.label', 'The need'), h('h3', item.needLine), item.need.replace(/[.]$/, '') === item.needLine ? null : cut(item.need), h('p.has-it', h('span.label', 'Who has it'), h('br'), item.audience || h('span.faint', 'Not recorded'))),
      h('section.stop-at.the-tool.is-grey', h('span.pin.is-claim', { 'aria-hidden': 'true' }), h('h2.label', 'Closest existing solution'), h('h3', item.alternative.name), cut(item.alternative.does), item.alternative.url && h('p.src', outside('Link from the agent, not checked', item.alternative.url)), below ?? said('claim')))))

// The next ideas on the map, so the trail goes on.
const near = (item, list) => {
  const place = list.findIndex(one => one.id === item.id), next = list.slice(place + 1, place + 3)
  return place >= 0 && next.length ? h('section.nearby', h('h2.label', 'Next on the map'), h('ul.rows', next.map(one => h('li.row.cols', rowNear(one), rowWater(one), h('div.row-idea.far', h('div.row-main', h('a.row-title.sign', { href: at(one.id), 'data-keep': `next-${one.id}` }, h('span', one.title)))))))) : null
}
const STATUS = { saved: ['bookmark!', 'Saved'], dismissed: ['close', 'Dismissed'], implemented: ['built', 'Implemented'] }
const agentName = agent => ({ claude: 'Claude Code', codex: 'Codex', other: 'Another MCP client' })[agent?.name ?? agent] ?? agent?.name ?? agent

export const render = (data, ctx) => {
  if (data.move) { ctx.go(data.move, { replace: true }); return h('div') }
  let { item, list, page } = data, just = null
  // Back on Home, the row beside a decided idea is the current one.
  const place = () => { const index = list.findIndex(one => one.id === item.id); remember(gone(item) ? (list[index + 1] ?? list[index - 1])?.id : item.id) }
  place()
  const root = h('div.map.idea')
  const toolbar = () => {
    const place = list.findIndex(one => one.id === item.id), before = list[place - 1], after = list[place + 1]
    const step = (glyph, name, target) => target ? h('a.btn.icon', { href: at(target.id), 'aria-label': `${name}: ${target.title}`, title: name, 'data-keep': name }, icon(glyph)) : h('button.btn.icon', { type: 'button', disabled: true, 'aria-label': name }, icon(glyph))
    const from = item.kind === 'discover' ? h('a.named', { href: `/discover/${encodeURIComponent(item.from.topic)}` }, badge(item.from), item.from.topic) : h('a.named', { href: `/projects/${item.from.id}` }, badge(item.from), item.from.name)
    return h('div.idea-bar', back(origin.name, origin.href), from, tabs('Idea', [[at(item.id), 'Trail'], [at(item.id, '/changes'), 'What changed', item.updates.length], [at(item.id, '/history'), 'Decisions', item.history.length]], at(item.id, page ? `/${page}` : '')),
      h('div.push', place >= 0 && [h('span.soft.nums', `${place + 1} of ${list.length}`), step('up', 'Previous idea', before), step('down', 'Next idea', after)]))
  }
  const run = async action => {
    const { item: next, error } = await decide(item, action, () => root.isConnected && run(action))
    if (next) item = next
    place()
    just = error ? null : action === 'undo' ? null : action
    draw()
    const control = root.querySelector('.decide button, .decided button'); control?.focus({ preventScroll: true })
    if (!error && action === 'undo') notice('Undone.')
  }
  const decision = () => {
    const state = STATUS[item.decision], receipt = (just || state) && h('p.decided', { role: 'status' }, icon(state?.[0] ?? 'check'), h('span', h('b', just ? DECIDED[just] : state[1]), just ? null : [' ', item.decided ? time(item.decided, on) : h('span.faint', 'on a date that was not recorded')]), just ? act('Undo', () => run('undo')) : item.decision === 'saved' && act('Remove from Saved', () => run('unsave')))
    const buttons = item.decision === 'dismissed' || item.decision === 'implemented' ? [button('Restore', () => run('restore'))]
      : [item.decision !== 'saved' && button('Save', () => run('save'), { kind: 'main', glyph: 'bookmark' }), button('Dismiss', () => run('dismiss'), { glyph: 'close' }), button('Mark as implemented', () => run('implement'), { glyph: 'built' })]
    const closed = item.resolved && h('p.decided', icon('check'), h('span', h('b', 'Resolved'), ' ', time(item.checks[0].checked, on)))
    return [closed, receipt, h('div.decide', buttons)]
  }
  const draw = (into = put) => {
    const pageView = page === 'changes' ? changes(item) : page === 'history' ? history(item, () => run('undo')) : null
    if (pageView) { root.className = 'plain'; return into(root, toolbar(), h('div.head.sub-head', h('h1', { tabindex: -1 }, item.title)), pageView) }
    root.className = 'map idea'
    const { from } = item, record = item.notes
    into(root, river(), toolbar(), trail(item, {
      signClass: item.resolved || item.decision === 'dismissed' || item.decision === 'implemented' ? 'is-off' : 'is-on',
      mine: item.resolved ? h('div.mine', said('you'), h('p', `Closed by: ${item.checks[0].source}`), h('p.small', time(item.checks[0].checked)), act('Reopen the gap', () => upstream()))
        : item.check?.kind === 'supported' ? h('div.mine', said('you'), h('p', item.check.observation), h('p.small', item.check.source, ', ', time(item.check.at, on)), act('Mark the gap as closed', () => upstream())) : h('div.mine', act('Mark the gap as closed', () => upstream())),
      below: item.kind === 'discover' && item.alternative.comparison ? [h('p.text', h('mark', item.alternative.comparison.quote)), said('report')] : null,
      body: [h('p.proposal', { class: weight(item.proposal) > 260 && 'is-long' }, item.proposal), decision(),
        h('div.record', facts([
          ['Type', kindOf(item) ?? h('span.faint', 'Not recorded')],
          item.kind === 'discover' ? ['Topic', from.topic] : ['Project', [from.name, from.github && [' at commit ', commit(from.github)]]],
          ['Returned by', item.agent ? [agentName(item.agent), ', ', time(item.received, on)] : [h('span.faint', 'Agent not recorded'), ', ', time(item.received, on)]],
          ['Record', [h('span.mono', item.id.slice(0, 12)), `, revision ${item.revision}`]]])),
        record.length ? h('section', h('h2.label', 'Agent notes, not checked'), h('ul.notes', record.map(note => h('li', h('p', note.observation), h('p.small.faint', note.source, ', ', time(note.received, on)))))) : null,
        h('div.idea-more', h('a.link', { href: `/runs/new?idea=${encodeURIComponent(item.id)}`, 'data-keep': 'ask' }, 'Ask an agent to check this'), act('Copy as JSON', event => copy(JSON.stringify(item.raw, null, 2), event.currentTarget)))] }), near(item, list))
  }
  // The dialog acts on the idea as it shows it. If another window changed it, the person sees the new one first.
  const upstream = () => {
    let seen = item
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
      notice(closed ? (gone(item) ? 'The gap is open again. Your decision did not change.' : 'The gap is open again. The idea is back on Home.') : 'The idea moved to Resolved. Your decision did not change.')
    }
    let confirm
    dialog(closed ? 'Reopen the gap?' : 'Does another tool close this gap now?', close => [
      gap,
      !closed && h('p', 'If it does, the idea leaves Home and moves to Resolved in your library. You can reopen the gap later.'),
      closed ? [h('p', gone({ ...seen, resolved: false }) ? 'The idea stays in your library with your decision. The earlier check stays in its history.' : 'The idea returns to Home. The earlier check stays in its history.'), problem] : source,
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
const changes = item => !item.updates.length ? h('div.empty', h('p.sign.is-off', 'No updates yet'), h('p.lead', 'When a later result adds evidence to this idea, the difference appears here.'))
  : h('ol.log', item.updates.map(update => h('li', h('div', h('h2', time(update.date, value => when(value).split(',')[0])), h('p.small.faint', `Revision ${update.revision}`), onlyRepeated(update.changes) && h('p.small', 'Only repeated evidence')), h('div', update.changes.map(change => h('div.diff',
    h('div', h('p.label', `${cite(change.id)}, before`), change.before ? h('p', change.before) : h('p.none', 'Not in the earlier revision')),
    h('div', h('p.label', change.repeated ? 'After, the same evidence again' : 'After'), change.after ? h('p', change.after) : h('p.none', 'Removed'))))))))

const history = (item, undo) => !item.history.length ? h('div.empty', h('p.sign.is-off', 'No decision yet'), h('p.lead', 'Save, dismiss or mark the idea as implemented on its trail.'))
  : h('ol.steps-line', item.history.map((entry, index) => h('li', entry.decided_at ? time(entry.decided_at) : h('time', 'Date not recorded'), h('p.strong', { saved: 'Saved', dismissed: 'Dismissed', implemented: 'Marked as implemented', active: item.history[index + 1]?.state === 'saved' ? 'Removed from Saved' : item.history[index + 1] ? 'Restored' : 'Not saved' }[entry.state]), index === 0 && entry.decided_at && button('Undo', undo, { kind: 'slim', glyph: 'undo' }), index === 0 && !entry.decided_at && h('p.small.faint', 'An earlier version of NeedHound set this without a date, so it cannot be undone.'))))
