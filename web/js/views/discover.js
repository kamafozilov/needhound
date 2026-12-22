import { h, put, button, go, back, outside, icon, time, say, field, notice, badge, card, empty, page as frame, redraw, waiting, focus } from '../ui.js'
import { get, prepare, approve, cancel } from '../api.js'
import { need, refresh, store } from '../state.js'
import { gate, step, RETURN } from '../gates.js'
import { draft } from '../draft.js'
import { removal } from '../removal.js'
import { at, count, day, number, list as words } from '../format.js'

export const section = 'discover'
export const title = data => data.topic?.topic ?? 'Discover'
const path = topic => `/discover/${encodeURIComponent(topic)}`
const TOPIC = /^[A-Za-z0-9 -]{1,64}$/

export const load = async ({ params, query }) => {
  await need('library', 'schedule')
  if (!params.topic) return { list: await get('/public/discover'), prefill: query.get('topic') ?? '' }
  try { return { topic: await get(`/public/discover/${encodeURIComponent(params.topic)}`), again: query.get('next') } } catch (error) { if (error.status === 404) error.what = 'topic'; throw error }
}
export const render = (data, ctx) => data.topic ? results(data.topic, ctx, data.again) : start(data, ctx)

// What is asked before anything leaves this computer. Used for a new search, a repeat and a retry.
const review = (offer, { onback, ondone, known, from = 'Change the topic' }) => {
  const root = h('div.fill'), { plan } = offer; let trouble = null, current = offer
  const send = async event => {
    event.currentTarget.disabled = true
    const run = approve('/public/discover', current)
    run.then(() => ondone('done')).catch(error => { if (root.isConnected) { trouble = error.code === 'expired' || error.code === 'used' ? 'This review expired. Nothing was sent.' : error.code === 'stale' ? 'This topic changed in another window. Nothing was sent.' : `Nothing was sent. ${error.message}`; draw(); focus(root.querySelector('.say.is-alert')) } })
    await Promise.race([run.catch(() => {}), new Promise(done => setTimeout(done, 400))])
    if (!trouble) { await refresh('state'); ondone('started') }
  }
  const drop = () => { cancel('/public/discover', current).catch(() => {}); onback() }
  const service = (name, text, limit, skipped) => h('li', h('div.tick.is-fixed', icon(skipped ? 'close' : 'send'), h('span.strong', name), h('span.aside.mono', skipped ? 'Not contacted' : limit), h('span.more-text', skipped ? 'This source finished last time, so its reports are kept.' : text)))
  const draw = () => put(root, step({ crumb: button(h('span.clip', from), drop, { kind: 'quiet back', glyph: 'left', keep: 'back' }), title: plan.retry ? 'Try the failed source again' : known ? `Search again for “${plan.topic}”` : `Search for “${plan.topic}”`, note: plan.retry ? 'Only the source that failed is contacted.' : 'This is everything that would leave your computer.' }, [
    trouble && say(trouble, { kind: 'alert', actions: button('Prepare it again', async () => { try { current = await prepare('/public/discover', { topic: plan.topic, retry: plan.retry }); trouble = null; draw() } catch (error) { notice(error.message, { kind: 'alert' }) } }) }),
    card('What is sent', {}, h('ul.ticks',
      service('GitHub issues', [h('span.mono.query', plan.query ?? ''), 'The newest 10 public issues for these words.'], 'api.github.com', !plan.query),
      service('Ask HN', 'The first 12 posts of the public Ask HN list. NeedHound looks for your topic in them on this computer, so Ask HN never receives it.', 'hacker-news.firebaseio.com', !plan.ask))),
    h('p.small.faint', 'Both services see your IP address, as with any website. NeedHound sends no name, account or project.')],
  [known ? gate('open', 'You searched this before', h('p', known)) : null,
    gate('now', plan.retry ? 'Contact the source once' : 'Search once', [h('p', 'It takes a few seconds, or over two minutes if a service is slow. You can stop it.'), h('div.row-btns', button(plan.retry ? 'Try again once' : 'Search once', send, { kind: 'main', keep: 'send', disabled: Boolean(trouble) }), button('Cancel', drop))]),
    gate('later', 'Choose reports to share', h('p', 'Nothing goes to an agent with this step.')), RETURN(), gate('later', 'Check the gap yourself', h('p', 'Only you can turn a result into an idea.'))]))
  draw()
  return root
}
const ask = async (topic, retry) => prepare('/public/discover', { topic, retry })

const start = ({ list, prefill }, ctx) => {
  const root = h('div.fill'), input = h('input.input', { type: 'text', autocomplete: 'off', spellcheck: 'false', 'data-keep': 'topic', placeholder: 'webhook retries' })
  input.value = prefill
  const topic = field('Topic', input, 'Two to four words work best. English letters, digits, spaces and hyphens, up to 64.')
  const submit = async event => {
    event.preventDefault()
    const text = input.value.trim()
    if (!TOPIC.test(text)) return topic.wrong(!text ? 'Type a topic first.' : text.length > 64 ? `Shorten this to 64 characters. It has ${text.length}.` : 'Use English letters, digits, spaces and hyphens only. The public search does not accept other characters.')
    topic.wrong('')
    try {
      const offer = await ask(text), known = list.find(one => one.topic === offer.plan.topic)
      put(root, review(offer, { onback: () => { put(root, page()); input.focus() }, ondone: () => ctx.active() && ctx.go(path(offer.plan.topic)), known: known?.checked && `Last search: ${at(known.checked)}.` }))
      scrollTo(0, 0); root.querySelector('h1').focus({ preventScroll: true })
    } catch (error) { if (error.code === 'pending_review') return ctx.go(`/schedule/discover/${encodeURIComponent(text.toLowerCase())}`); topic.wrong(error.message) }
  }
  const row = one => {
    const found = store.library.ideas.filter(raw => raw.analysis?.reviewed.selection.topic === one.topic), idea = found[0]
    const result = idea ? [h('a.quiet-link.clip', { href: `/ideas/${idea.id}`, 'data-keep': `/ideas/${idea.id}`, title: idea.analysis.reply.title }, idea.analysis.reply.title), found.length > 1 && h('p.small.faint', `and ${count(found.length - 1, 'more idea')}`)]
      : h('span.faint', one.pending ? 'New reports are waiting for you' : !one.checked ? 'No search has finished' : one.leads < 2 ? 'One report is not enough' : one.analyses ? 'No idea yet' : 'No agent has looked yet')
    return h('li.entry.is-topic', h('div.entry-name', badge({}, true), h('div', h('a.entry-title', { href: path(one.topic), 'data-keep': one.topic }, one.topic), h('p.small.faint', one.partial ? 'One source failed' : one.scheduled ? 'On a schedule' : 'When you ask'))),
      h('p.cell.nums', one.checked ? count(one.leads, 'report') : h('span.faint', 'None')), h('p.cell', one.checked ? time(one.checked) : h('span.faint', 'Not finished')), h('div.cell', result),
      h('div.entry-act', one.pending ? go('Review', `/schedule/discover/${encodeURIComponent(one.topic)}`, { kind: 'slim', keep: `do-${one.topic}` }) : go('Open', path(one.topic), { kind: 'slim', keep: `do-${one.topic}`, 'aria-label': `Open ${one.topic}` })))
  }
  const page = () => frame({ title: 'Discover', note: 'Find people who report the same problem in public, and the gap that no tool closes yet.' },
    h('section.card.search-box', h('form', { onsubmit: submit }, h('h2', 'Find a need worth a new project'), h('div.search-line', topic, h('button.btn.main', { type: 'submit', 'data-keep': 'review' }, icon('search'), 'Review the search')), h('p.small.faint.search-note', icon('shield', 14), 'Nothing is sent yet. You see the exact request first.'))),
    list.length ? h('section.card', h('header.card-head', h('h2', 'Your topics'), h('span.card-note', number(list.length))), h('div.entry.is-topic.ledger-head', { 'aria-hidden': 'true' }, ['Topic', 'Found', 'Last check', 'Result', ''].map(name => h('span', name))), h('ul.ledger', { 'aria-label': 'Your topics' }, list.map(row)))
      : card('How it works', {}, h('ol.how', [['Two or more people', 'describe the same problem in their own words.'], ['Your agent compares', 'their reports with the closest existing tool.'], ['You check the gap', 'before it becomes an idea.']].map(([one, two], index) => h('li', h('b', String(index + 1)), h('p', h('span.strong', one), ' ', two))))))
  return put(root, page())
}

const results = (first, ctx, again) => {
  const root = h('div.fill'); let topic = first, view = first.partial ? 'partial' : 'complete', opened = null
  const picked = new Set(draft.topic?.topic === first.topic && draft.topic.revision === first.revision ? draft.topic.reports.map(one => one.id) : [])
  let limit = false, moved = false
  const current = () => topic[view] ?? topic.partial ?? topic.complete
  const reload = async () => { const revision = topic.revision; topic = await get(`/public/discover/${encodeURIComponent(topic.topic)}`); await refresh('library'); if (topic.revision !== revision) { view = topic.partial ? 'partial' : 'complete'; if (picked.size) moved = true; picked.clear() } draw() }
  const search = async retry => {
    try { const offer = await ask(topic.topic, retry); put(root, review(offer, { onback: draw0, from: topic.topic, ondone: () => ctx.active() && reload(), known: current() && `Last complete search: ${topic.complete ? at(topic.complete.github.checked) : 'none yet'}.` })); scrollTo(0, 0); root.querySelector('h1').focus({ preventScroll: true }) }
    catch (error) { error.code === 'pending_review' ? ctx.go(`/schedule/discover/${encodeURIComponent(topic.topic)}`) : notice(error.message, { kind: 'alert' }) }
  }
  const stop = async () => { await approve(`/public/discover/${encodeURIComponent(topic.topic)}/stop`); await refresh('state'); await reload() }

  const collecting = () => {
    const { stage } = topic, WORDS = { waiting: ['later', 'Waiting'], checking: ['now', 'Checking now'], done: ['done', 'Done'], failed: ['stop', 'Failed'] }
    return frame({ crumb: back('Discover', '/discover'), title: `Searching for “${topic.topic}”`, note: 'You can leave this screen. The search goes on, and the result waits here.', acts: button('Stop', stop, { glyph: 'stop' }) },
      card('Progress', {}, h('ol.flow', { 'aria-live': 'polite' }, [['GitHub issues', stage.github], ['Ask HN', stage.ask]].map(([name, state]) => h('li', { class: `is-${WORDS[state][0]}` }, h('div', h('h3', name), state === 'checking' ? waiting('Checking now') : h('p', WORDS[state][1])))), h('li.is-later', h('div', h('h3', 'Group the reports'), h('p', 'On this computer')))), h('p.card-text.small.faint', 'If you stop, the sources that finished are kept.')))
  }

  const reports = () => current().leads.flat()
  // While a newer search is not complete, no report can be chosen, also not from the older complete one.
  const unfinished = () => Boolean(topic.partial || topic.stopped || topic.interrupted)
  const toggle = (report, lead, on) => {
    if (on && picked.size >= 3) { limit = true; draw(); return }
    limit = false; for (const other of lead) picked.delete(other.id)
    if (on) picked.add(report.id)
    draw()
  }
  const origin = report => report.id.startsWith('github') ? ['GitHub issue', report.id.replace('github:', '')] : ['Ask HN', null]
  // The list on the left, the report that is open on the right. In a narrow window the report opens inside the list.
  const narrow = matchMedia('(max-width: 939px)')
  const show = index => { opened = index; draw(); focus(root.querySelector(`[data-lead="${index}"]`)) }
  const reading = (lead, index) => {
    const full = one => h('article.report', h('h3', one.title), h('p.small.faint', origin(one).filter(Boolean).join(', '), ', ', time(one.published, day)), h('p.report-text', one.excerpt), one.excerpt.endsWith('…') && h('p.small.faint', 'The excerpt is cut here. Open the original for the rest.'),
      h('div.report-foot', outside('Open the original', one.url), lead.length > 1 && !unfinished() && h('label.pick', h('input.box', { type: 'radio', name: `lead-${index}`, checked: picked.has(one.id), 'data-keep': `use-${one.id}`, onchange: () => toggle(one, lead, true) }), h('span', 'Use this report'))))
    return h('div.reading', { id: 'reading' }, lead.length > 1 && h('p.reading-note', icon('info'), h('span', 'Grouped because the reports link to each other or share the same words. An idea needs separate people.')), lead.map(full))
  }
  const leadRow = (lead, index) => {
    const report = lead.find(one => picked.has(one.id)) ?? lead[0], on = picked.has(report.id), here = opened === index
    return h('li.tip', { class: [on && 'is-picked', here && 'is-open'].filter(Boolean).join(' ') || null },
      current().leads.length < 2 || unfinished() ? h('span.line-mark', icon('report')) : h('label.lead-tick', h('input.box', { type: 'checkbox', checked: on, 'data-keep': `pick-${index}`, onchange: event => toggle(report, lead, event.target.checked), 'aria-label': `Choose: ${report.title}` })),
      h('div.lead-text', h('h3', h('button.lead-open', { type: 'button', 'aria-expanded': narrow.matches ? String(here) : null, 'aria-pressed': narrow.matches ? null : String(here), 'data-keep': `open-${index}`, 'data-lead': index, onclick: () => { opened = here && narrow.matches ? null : index; draw() } }, lead[0].title)),
        h('p.small.faint', origin(report)[0], ', ', time(report.published, day), lead.length > 1 && `. ${lead.length} reports of one incident count as one`), !(here && narrow.matches) && h('p.lead-cut', report.excerpt)),
      here && narrow.matches && reading(lead, index))
  }
  const coverage = () => { const now = current(), part = (name, unit, source) => h('span.fact', { class: source.error && 'is-bad' }, icon(source.error ? 'alert' : 'check', 14), h('span', !source.error?.startsWith(name) && `${name} `, source.error ? source.error : [count(source.count, unit), ', ', time(source.checked, at)])); return [part('GitHub', 'issue', now.github), part('Ask HN', 'post', now.ask), topic.unchanged && h('span.fact', icon('info', 14), 'Same reports as last time')] }

  const earlier = () => topic.analyses.length > 0 && card('Earlier results', { note: String(topic.analyses.length) }, h('ul.lines', topic.analyses.map(one => { const made = store.library.ideas.find(raw => raw.id === one.idea_id); return h('li', h('a.line', { href: made ? `/ideas/${made.id}` : `${path(topic.topic)}/${one.reference}`, 'data-keep': one.reference }, h('span.line-mark', icon(made ? 'idea' : 'result')), h('span.line-main', h('span', one.reply.title ?? 'No idea'), h('small', made ? 'Your idea' : one.reply.kind !== 'candidate' ? 'The agent found too little evidence' : one.assessment ? (one.assessment.kind === 'solved' ? 'You found it already solved' : 'You found too little evidence') : 'Candidate, waiting for your check')), h('span.line-end', time(one.received, day)))) })))
  // One bar for the choice: which reports, and the way on.
  const bar = () => {
    const chosen = reports().filter(one => picked.has(one.id)), known = topic.analyses.find(one => String([...one.reviewed.selection.ids].sort()) === String(chosen.map(one => one.id).sort()))
    const share = () => { draft.topic = { topic: topic.topic, revision: topic.revision, reports: chosen }; ctx.go(`/runs/new?topic=${encodeURIComponent(topic.topic)}`) }
    if (unfinished()) return h('section.action-bar', { 'aria-label': 'Finish the search first' }, moved && say('The search changed, so your choice was cleared.', { kind: 'alert' }), h('div.action-text', h('p.strong', 'Finish the search first'), h('p.small', 'You can choose reports when both sources have answered. Then no newer report is left out.')), view === 'complete' && topic.partial && h('div.row-btns', button('Try again', () => search(true), { kind: 'main', keep: 'finish' })))
    if (current().leads.length < 2) return h('section.action-bar', { 'aria-label': 'Not enough for an idea' }, h('div.action-text', h('p.strong', 'Not enough for an idea'), h('p.small', 'Only one independent report was found. Two people can share a need, one cannot show it.')), h('div.row-btns', go('Try other words', `/discover?topic=${encodeURIComponent(topic.topic)}`, { kind: 'main' })))
    return h('section.action-bar', { 'aria-label': 'Your choice' }, limit && say('Three reports at most. Remove one to choose another.'), moved && say('The search changed, so your choice was cleared. Choose again from the new reports.', { kind: 'alert' }),
      known && say('You already have a result for exactly these reports.', { actions: go('Open that result', `${path(topic.topic)}/${known.reference}`, { kind: 'slim' }) }),
      h('div.action-text', h('p.strong', chosen.length ? `${chosen.length} of 3 reports chosen` : 'Which reports describe the same need?'), h('p.small', chosen.length === 1 ? 'Choose a second, independent report.' : 'Choose two or three from different people. You see the exact text before you share it.')),
      h('div.row-btns', chosen.length > 0 && button('Clear', () => { picked.clear(); limit = false; draw() }, { kind: 'quiet' }), button('Continue', share, { kind: 'main', 'aria-disabled': String(chosen.length < 2), keep: 'continue', ...(chosen.length < 2 && { onclick: () => notice(chosen.length ? 'One report is not enough. Choose a second, independent one.' : 'Choose two or three reports first.', { glyph: 'info' }) }) })))
  }
  const main = () => {
    const now = current(), newer = topic.partial && topic.complete, both = now?.github.error && now?.ask.error, more = [button('Remove topic', () => removal('topic', topic.topic, topic.topic, () => ctx.go('/discover')), { glyph: 'trash' }), go('Set a schedule', `/schedule/discover/${encodeURIComponent(topic.topic)}?set=1`, { glyph: 'calendar' }), button('Search again', () => search(false), { glyph: 'again' })]
    const head = { crumb: back('Discover', '/discover'), mark: badge({}, true), title: topic.topic, acts: more }
    if (!now) return frame(head, h('section.card', empty('search', topic.stopped ? 'You stopped this search' : topic.interrupted ? 'NeedHound restarted during this search' : 'No search has finished', topic.interrupted ? `${words(topic.interrupted)} finished and is kept. Approve the search again to go on from there.` : topic.stopped?.github ? 'GitHub had finished, and its reports are kept. Search again to add Ask HN.' : 'Nothing was collected.', button('Review the search', () => search(false), { kind: 'main' }))))
    head.note = coverage()
    const failed = [now.github.error && 'GitHub', now.ask.error && 'Ask HN'].filter(Boolean)
    const notes = [
      topic.interrupted && say(`NeedHound restarted during a newer search. ${words(topic.interrupted)} had finished and is kept. Approve it again to go on from there.`, { kind: 'alert', actions: button('Continue the search', () => search(false)) }),
      topic.stopped && say('You stopped a newer search. The sources that had finished are kept.'),
      failed.length > 0 && say(both ? 'Neither source answered, so there is nothing new to show.' : `${failed[0]} failed, so this search is not complete. The reports below come from the other source.`, { kind: 'alert', actions: [button(both ? 'Try both again' : `Try ${failed[0]} again`, () => search(true)), newer && view === 'partial' && button(`Show the complete search from ${at(topic.complete.github.checked)}`, () => { view = 'complete'; picked.clear(); opened = null; draw() }, { kind: 'quiet' })] }),
      newer && view === 'complete' && say(`This is the last complete search. A newer one from ${at(topic.partial.ask.checked)} is not complete.`, { actions: button('Show the newer search', () => { view = 'partial'; picked.clear(); opened = null; draw() }) })].filter(Boolean)
    if (!now.leads.length) return frame(head, notes, !both && h('section.card', empty('search', 'No matching reports', `NeedHound looked at ${count(now.github.count, 'GitHub issue')} and ${count(now.ask.count, 'Ask HN post')} on ${at(now.github.checked)}. This does not mean nobody has the problem. Try fewer or simpler words.`, go('Try another topic', `/discover?topic=${encodeURIComponent(topic.topic)}`, { kind: 'main' }))), earlier())
    if (!narrow.matches) opened = Math.min(opened ?? 0, now.leads.length - 1)
    const keys = event => { const at = event.target.dataset?.lead; if (at == null) return; const step = { ArrowDown: 1, ArrowUp: -1 }[event.key], next = step && root.querySelector(`[data-lead="${Number(at) + step}"]`); if (next) { event.preventDefault(); narrow.matches ? focus(next) : show(Number(at) + step) } }
    return frame({ ...head, kind: 'results' }, notes, h('div.reports',
      h('section.card.leads', h('header.card-head', h('h2', count(now.leads.length, 'separate report'))), h('ol', { onkeydown: keys }, now.leads.map(leadRow)), bar()),
      h('div.reports-side', !narrow.matches && h('section.card', h('header.card-head', h('h2', 'Report'), h('span.card-note', `${opened + 1} of ${now.leads.length}`), h('div.card-more', h('button.btn.icon.slim', { type: 'button', disabled: opened < 1, 'aria-label': 'Previous report', title: 'Previous report', 'data-keep': 'report-up', onclick: () => { opened--; draw() } }, icon('up')), h('button.btn.icon.slim', { type: 'button', disabled: opened >= now.leads.length - 1, 'aria-label': 'Next report', title: 'Next report', 'data-keep': 'report-down', onclick: () => { opened++; draw() } }, icon('down')))), reading(now.leads[opened], opened)), earlier())))
  }
  const page = () => topic.stage ? collecting() : main()
  const draw = () => redraw(root, page())
  const draw0 = () => { put(root, page()); root.querySelector('h1')?.focus({ preventScroll: true }) }
  ctx.changed = async () => { if (topic.stage || store.state.collecting.includes(topic.topic)) { const was = topic.stage; await reload(); if (was && !topic.stage) root.querySelector('h1')?.focus({ preventScroll: true }) } else { const next = await get(`/public/discover/${encodeURIComponent(topic.topic)}`); if (next.revision !== topic.revision) reload() } }
  const turned = () => root.isConnected ? topic.stage || !root.querySelector('.results') || draw() : narrow.removeEventListener('change', turned)
  narrow.addEventListener('change', turned)
  put(root, page())
  if (again === 'search') search(false)
  return root
}
