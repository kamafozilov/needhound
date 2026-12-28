import { h, put, button, go, back, outside, icon, time, say, field, notice, quietNotice, badge, card, empty, page as frame, redraw, waiting, focus, act, link } from '../ui.js'
import { get, prepare, approve, cancel } from '../api.js'
import { need, refresh, store } from '../state.js'
import { gate, step } from '../gates.js'
import { draft } from '../draft.js'
import { removal } from '../removal.js'
import { at, count, day, number, list as words } from '../format.js'

export const section = 'discover'
export const title = data => data.topic?.topic ?? 'Discover'
const path = topic => `/discover/${encodeURIComponent(topic)}`
const route = topic => `/public/discover/${encodeURIComponent(topic)}`
const TOPIC = /^[A-Za-z0-9 -]{1,64}$/
const SOURCES = [['github', 'GitHub', 'issue'], ['ask', 'Ask HN', 'post']]
// The reasons that the library keeps, in words for this screen.
const WHY = { 'Unavailable': 'did not answer', 'Rate limited or denied': 'refused more requests for now', 'Incomplete or invalid response': 'gave an answer that NeedHound cannot use' }
const failure = (name, error) => `${name} ${WHY[error] ?? `failed: ${error}`}.`

export const load = async ({ params, query }) => {
  await need('library', 'schedule')
  if (!params.topic) return { list: await get('/public/discover'), prefill: query.get('topic') ?? '' }
  try { return { topic: await get(route(params.topic)), again: query.get('next') } } catch (error) { if (error.status === 404) error.what = 'topic'; throw error }
}
export const render = (data, ctx) => data.topic ? results(data.topic, ctx, data.again) : start(data, ctx)

// A search can end while the person reads another screen.
const arrived = async (topic, ctx) => {
  if (location.pathname === path(topic)) return
  const now = await get(route(topic)).catch(() => null)
  if (!now || now.stage || now.stopped) return
  const summary = now.unchanged ? 'Same reports as last time.' : now.proposals?.length ? `${count(now.proposals.length, 'local proposal')} to review.` : 'No new local proposal.'
  const text = now.unsaved ? `The search for “${topic}” could not be saved.` : now.partial ? `The search for “${topic}” is not complete.` : `The search for “${topic}” is finished. ${summary}`
  notice(text, { kind: now.unsaved ? 'alert' : '', action: ['Show', () => ctx.go(path(topic))] })
}

// What is asked before anything leaves this computer. Used for a new search, a repeat and a retry.
const review = (offer, { onback, ondone, known, failed, from = 'Change the topic' }) => {
  const root = h('div.fill'), { plan } = offer; let trouble = null, current = offer
  const one = !plan.query ? 'Ask HN' : !plan.ask ? 'GitHub' : null
  const refused = error => ({ expired: 'This review expired. Nothing was sent.', used: 'This review expired. Nothing was sent.', stale: 'This topic changed in another window. Nothing was sent.', lost: 'NeedHound stopped. Open this topic again to see what it kept.' })[error.code] ?? `Nothing was sent. ${error.message}`
  const send = async event => {
    event.currentTarget.disabled = true
    let over = false
    const run = approve('/public/discover', current).then(() => null, error => error).then(error => { over = true; return error })
    run.then(async error => {
      if (!error || (await get(route(plan.topic)).catch(() => null))?.unsaved) return ondone('done')
      if (root.isConnected) { trouble = refused(error); draw(); focus(root.querySelector('.say.is-alert')) }
    })
    while (!over) {
      await Promise.race([run, new Promise(done => setTimeout(done, 400))])
      if (over) return
      try { await refresh('state') } catch { return }
      if (store.state.collecting.includes(plan.topic)) return ondone('started')
    }
  }
  const drop = () => { cancel('/public/discover', current).catch(() => {}); onback() }
  const service = (name, text, limit, skipped) => h('li', h('div.tick.is-fixed', icon(skipped ? 'close' : 'send'), h('span.strong', name), h('span.aside', { class: !skipped && 'mono' }, skipped ? 'Not contacted' : limit), h('span.more-text', skipped ? 'Its reports from last time are kept.' : text)))
  const draw = () => put(root, step({ crumb: button(h('span.clip', from), drop, { kind: 'quiet back', glyph: 'left', keep: 'back' }),
    title: plan.retry ? (!one ? 'Try both sources again' : failed ? 'Try the failed source again' : `Search only ${one}`) : known ? `Search again for “${plan.topic}”` : `Search for “${plan.topic}”`,
    note: one ? (failed ? 'Only the source that failed is contacted.' : 'The other source finished last time, and its reports are kept.') : 'This is everything that would leave your computer.' }, [
    store.state.run?.target.kind === 'topic' && store.state.run.target.id === plan.topic && say('An agent has a run open for reports of this topic. A new search ends that run, and no result can come back from it.', { actions: go('Open that run', `/runs/${store.state.run.id}`) }),
    trouble && say(trouble, { kind: 'alert', actions: button('Prepare it again', async () => { try { current = await prepare('/public/discover', { topic: plan.topic, retry: plan.retry }); trouble = null; draw() } catch (error) { notice(error.message, { kind: 'alert' }) } }) }),
    card('What is sent', {}, h('ul.ticks',
      service('GitHub issues', [h('span.mono.query', plan.query ?? ''), 'The 10 open public issues that match these words best.'], 'api.github.com', !plan.query),
      service('Ask HN', [h('span.mono.query', plan.ask ?? ''), 'Up to 20 Ask HN posts that match these words best. The search of Hacker News is run by Algolia, so these words go to Algolia.'], 'hn.algolia.com', !plan.ask))),
    h('p.small.faint', 'Both services get only the words shown here, and see your IP address, as with any website. NeedHound sends no name, account or project.')],
  [known ? gate('open', 'You searched this before', h('p', known)) : null,
    gate('now', one ? `Contact ${one} once` : 'Search once', [h('p', 'It takes a few seconds, or up to 20 seconds if a service is slow. You can stop it.'), h('div.row-btns', button(plan.retry ? 'Try again once' : 'Search once', send, { kind: 'main', keep: 'send', disabled: Boolean(trouble) }), button('Cancel', drop, { kind: 'quiet' }))]),
    gate('later', 'Review local proposals', h('p', 'NeedHound looks for a shared problem and two specific clues. Nothing goes to an agent.')),
    gate('later', 'Check the gap yourself', h('p', 'Only you can turn a result into an idea. An agent review is optional.'))]))
  draw()
  return root
}
const ask = async (topic, retry) => prepare('/public/discover', { topic, retry })

const start = ({ list, prefill }, ctx) => {
  let reviewing = false
  const root = h('div.fill'), input = h('input.input', { type: 'text', autocomplete: 'off', spellcheck: 'false', 'data-keep': 'topic', placeholder: 'webhook retries' })
  input.value = prefill
  const topic = field('Topic', input, 'Two to four words work best. English letters, digits, spaces and hyphens, up to 64.')
  const submit = async event => {
    event.preventDefault()
    const text = input.value.trim()
    if (!TOPIC.test(text)) return topic.wrong(!text ? 'Type a topic first.' : text.length > 64 ? `Shorten this to 64 characters. It has ${text.length}.` : 'Use English letters, digits, spaces and hyphens only. The public search does not accept other characters.')
    topic.wrong('')
    try {
      const offer = await ask(text), name = offer.plan.topic, known = list.find(one => one.topic === name)
      reviewing = true
      put(root, review(offer, { onback: () => { reviewing = false; put(root, page()); input.focus() }, ondone: () => ctx.active() ? ctx.go(path(name)) : arrived(name, ctx), known: known?.checked && `Last search: ${at(known.checked)}.` }))
      scrollTo(0, 0); root.querySelector('h1').focus({ preventScroll: true })
    } catch (error) { if (error.code === 'pending_review') { const same = one => one.toLowerCase().split(/ +/).join(' '); return ctx.go(`/schedule/discover/${encodeURIComponent(list.find(one => same(one.topic) === same(text))?.topic ?? text)}`) }; topic.wrong(error.message) }
  }
  const row = one => {
    const found = store.library.ideas.filter(raw => raw.analysis?.reviewed.selection.topic === one.topic), idea = found[0], live = store.state.collecting.includes(one.topic)
    const result = !live && !one.pending && one.proposals ? h('a.quiet-link', { href: path(one.topic) }, count(one.proposals, 'proposal to check', 'proposals to check'))
      : idea && !live && !one.pending ? [h('a.quiet-link.clip', { href: `/ideas/${idea.id}`, 'data-keep': `/ideas/${idea.id}`, title: idea.analysis.reply.title }, idea.analysis.reply.title), found.length > 1 && h('p.small.faint', `and ${count(found.length - 1, 'more idea')}`)]
      : h('span.faint', live ? 'Not finished yet' : one.pending ? 'New reports are waiting for you' : one.partial || !one.checked ? 'The search is not complete yet' : !one.leads ? 'No matching reports' : one.leads < 2 ? 'One report is not enough for an idea' : one.unchanged ? 'Same reports as last time' : 'No local proposal to check')
    const state = live ? waiting('Searching now') : one.failed.length ? h('p.small.is-bad', `${words(one.failed)} failed`) : h('p.small.faint', one.unfinished && one.checked ? 'A newer search did not finish' : one.scheduled ? 'On a schedule' : 'No schedule')
    return h('li.entry.is-topic', h('div.entry-name', badge({}, true), h('div', h('a.entry-title', { href: path(one.topic), 'data-keep': one.topic }, one.topic), state)),
      h('p.cell.nums', one.checked ? count(one.leads, 'report') : h('span.faint', 'None')), h('p.cell', one.checked ? time(one.checked) : h('span.faint', 'Not finished')), h('div.cell', result),
      h('div.entry-act', one.pending ? go('Review', `/schedule/discover/${encodeURIComponent(one.topic)}`, { kind: 'slim', keep: `do-${one.topic}`, 'aria-label': `Review: ${one.topic}` }) : go('Open', path(one.topic), { kind: 'slim', keep: `do-${one.topic}`, 'aria-label': `Open: ${one.topic}` })))
  }
  const page = () => frame({ title: 'Discover', note: 'Find product ideas in public reports. No project or agent required.' },
    h('section.card.search-box', h('form', { onsubmit: submit }, h('h2', 'Find a need worth a new project'), h('div.search-line', topic, h('button.btn.main', { type: 'submit', 'data-keep': 'review' }, icon('search'), 'Review the search')),
      !list.length && !store.library.ideas.length && !prefill && h('div.topic-examples.small', 'Try a topic:', ['webhook retries', 'CSV import', 'photo backup', 'export highlights'].map(text => act(text, () => { input.value = text; topic.wrong(''); input.focus() }, { 'aria-label': `Fill in ${text}` }))),
      h('p.small.faint.search-note', icon('shield', 14), 'Nothing is sent yet. You see the exact request first.'))),
    list.length ? h('section.card', h('header.card-head', h('h2', 'Your topics'), h('span.card-note', number(list.length))), h('div.entry.is-topic.ledger-head', { 'aria-hidden': 'true' }, ['Topic', 'Found', 'Last check', 'Result', ''].map(name => h('span', name))), h('ul.ledger', { 'aria-label': 'Your topics', class: list.length > 24 && 'is-long' }, list.map(row)))
      : card('How it works', { foot: 'Your topics stay here after the first search.' }, h('ol.how', [['Search once', 'for a task people struggle with on GitHub and Ask HN.'], ['Review a proposal', 'when local rules find matching problems in two reports.'], ['Check the gap', 'before saving an idea. Set a schedule to look for new evidence.']].map(([one, two], index) => h('li', h('b', String(index + 1)), h('p', h('span.strong', one), ' ', two))))))
  ctx.changed = async () => { list = await get('/public/discover'); await refresh('library'); if (!reviewing && ctx.active()) redraw(root, page()) }
  return put(root, page())
}

const results = (first, ctx, again) => {
  // A search that ended early hides behind the last complete one, until the person asks for its reports.
  const best = topic => topic.partial && !(topic.complete && (topic.stopped || topic.interrupted || topic.unsaved)) ? 'partial' : 'complete'
  const root = h('div.fill'); let topic = first, view = best(first), opened = null, early = false, reviewing = false
  const picked = new Set(draft.topic?.topic === first.topic && draft.topic.revision === first.revision ? draft.topic.reports.map(one => one.id) : [])
  let limit = false, moved = false, hinted = false
  const current = () => topic[view] ?? topic.partial ?? topic.complete
  const kept = () => SOURCES.filter(([key]) => topic.partial?.[key] && !topic.partial[key].error).map(([, name]) => name)
  const missing = () => SOURCES.map(([, name]) => name).filter(name => !kept().includes(name))
  const turn = next => { view = next; early = next === 'partial'; picked.clear(); opened = null; draw() }
  const reload = async () => {
    const { revision, stage } = topic
    topic = await get(route(topic.topic)); await refresh('library')
    if (stage && !topic.stage) view = best(topic)
    if (topic.revision !== revision) { view = best(topic); early = false; opened = null; if (picked.size) moved = true; picked.clear() }
    if (!reviewing && ctx.active()) draw()
  }
  const search = async retry => {
    try {
      const offer = await ask(topic.topic, retry)
      reviewing = true
      put(root, review(offer, { onback: () => { reviewing = false; draw0() }, from: topic.topic, failed: SOURCES.some(([key]) => topic.partial?.[key]?.error), ondone: async () => { reviewing = false; if (ctx.active()) await reload(); else await arrived(topic.topic, ctx) }, known: current() && `Last complete search: ${topic.complete ? at(topic.complete.github.checked) : 'none yet'}.` }))
      scrollTo(0, 0); root.querySelector('h1').focus({ preventScroll: true })
    } catch (error) { error.code === 'pending_review' ? ctx.go(`/schedule/discover/${encodeURIComponent(topic.topic)}`) : error.code === 'stale' ? (await reload(), notice('This topic changed in another window. Look at it again.', { kind: 'alert' })) : notice(error.message, { kind: 'alert' }) }
  }
  const resume = () => search(kept().length > 0)
  const stop = async () => { try { await approve(`${route(topic.topic)}/stop`) } finally { await refresh('state'); await reload() } }

  const STAGE = { waiting: ['later', 'Waiting'], checking: ['now', 'Checking now'], done: ['done', 'Done'], failed: ['stop', 'Failed'] }
  const collecting = () => {
    const source = ([key, name]) => { const state = topic.stage[key], found = topic.partial?.[key]; return h('li', { class: `is-${STAGE[state][0]}` }, h('div', h('h3', key === 'github' ? 'GitHub issues' : name), state === 'checking' ? waiting('Checking now') : h('p', !found || state === 'waiting' ? STAGE[state][1] : found.error ? failure(name, found.error) : `Done, ${count(found.count, 'report')}`))) }
    return frame({ crumb: back('Discover', '/discover'), mark: badge({}, true), title: `Searching for “${topic.topic}”`, note: 'You can leave this screen. The search goes on, and the result waits here.', acts: button('Stop', stop, { glyph: 'stop' }), kind: 'is-narrow' },
      card('Progress', { foot: 'If you stop, the sources that finished are kept.' }, h('ol.flow', { 'aria-live': 'polite' }, SOURCES.map(source), h('li.is-later', h('div', h('h3', 'Group the reports'), h('p', 'On this computer'))))))
  }

  const reports = () => current().leads.flat()
  // While a newer search is not complete, no report can be chosen, also not from the older complete one.
  const closed = () => Boolean(topic.partial) || current().leads.length < 2
  const toggle = (report, lead, on) => {
    if (hinted) { hinted = false; quietNotice() }
    if (on && picked.size >= 3) { limit = true; draw(); return }
    limit = false; for (const other of lead) picked.delete(other.id)
    if (on) picked.add(report.id)
    draw()
  }
  const origin = report => { const [, owner, name, , issue] = new URL(report.url).pathname.split('/'); return report.id.startsWith('github') ? `GitHub issue, ${owner}/${name}#${issue}` : 'Ask HN' }
  // The list on the left, the report that is open on the right. In a narrow window the report opens inside the list.
  const narrow = matchMedia('(max-width: 939px)')
  const show = index => { opened = index; draw(); focus(root.querySelector(`[data-lead="${index}"]`)) }
  const reading = (lead, index) => {
    const full = one => h('article.report', h('h3', one.title), h('p.small.faint', origin(one), ', ', time(one.published, day)), h('p.report-text', one.excerpt), one.excerpt.endsWith('…') && h('p.small.faint', 'The excerpt is cut here. Open the original for the rest.'),
      h('div.report-foot', outside('Open the original', one.url), lead.length > 1 && !closed() && h('label.pick', h('input.box', { type: 'radio', name: `lead-${index}`, checked: picked.has(one.id), 'data-keep': `use-${one.id}`, onchange: () => toggle(one, lead, true) }), h('span', 'Use this report'))))
    return h('div.reading', { id: `lead-${index}` }, lead.length > 1 && h('p.reading-note', icon('info'), h('span', 'Grouped because the reports link to each other, share the same words or come from one person. An idea needs separate people.')), lead.map(full),
      narrow.matches && h('div.row-btns.report-walk', index > 0 && button('Previous report', () => show(index - 1), { kind: 'slim', glyph: 'up' }), index < current().leads.length - 1 && button('Next report', () => show(index + 1), { kind: 'slim', glyph: 'down' }), button('Close', () => { opened = null; draw(); focus(root.querySelector(`[data-lead="${index}"]`)) }, { kind: 'slim quiet' })))
  }
  const leadRow = (lead, index) => {
    const report = lead.find(one => picked.has(one.id)) ?? lead[0], on = picked.has(report.id), here = opened === index
    return h('li.tip', { class: [on && 'is-picked', here && 'is-open'].filter(Boolean).join(' ') || null },
      closed() ? h('span.line-mark', icon('report')) : h('label.lead-tick', h('input.box', { type: 'checkbox', checked: on, 'data-keep': `pick-${index}`, onchange: event => toggle(report, lead, event.target.checked), 'aria-label': `Choose: ${report.title}` })),
      h('div.lead-text', h('h3', h('button.lead-open', { type: 'button', 'aria-expanded': String(here), 'aria-controls': `lead-${index}`, 'data-keep': `open-${index}`, 'data-lead': index, onclick: () => { opened = here && narrow.matches ? null : index; draw() } }, lead[0].title)),
        h('p.small.faint', topic.changed?.includes(report.id) && h('span.strong', 'New evidence · '), origin(report), ', ', time(report.published, day), lead.length > 1 && `. ${lead.length} reports of one incident or person count as one`), !(here && narrow.matches) && h('p.lead-cut', report.excerpt)),
      here && narrow.matches && reading(lead, index))
  }
  const coverage = () => {
    const now = current(), part = ([key, name, unit]) => { const source = now[key]; return h('li.fact', { class: source?.error && 'is-bad' }, icon(!source ? 'info' : source.error ? 'alert' : 'check', 14), h('span', !source ? `${name} was not finished` : source.error ? failure(name, source.error) : [`${name} ${count(source.count, unit)}, `, time(source.checked, at)])) }
    return h('ul.coverage', SOURCES.map(part), topic.unchanged && now === topic.complete && h('li.fact', icon('info', 14), 'Same reports as last time'))
  }

  const earlier = () => topic.analyses.length > 0 && card('Earlier results', { note: String(topic.analyses.length) }, h('ul.lines', topic.analyses.map(one => { const made = store.library.ideas.find(raw => raw.id === one.idea_id), open = one.reply.kind === 'candidate' && !one.assessment
    return h('li', h('a.line', { href: made ? `/ideas/${made.id}` : `${path(topic.topic)}/${one.reference}`, 'data-keep': one.reference }, h('span.line-mark', icon(made ? 'idea' : open ? 'target' : 'result')), h('span.line-main', h('span', one.reply.title ?? 'No idea'), h('small', made ? 'Your idea' : one.reply.kind !== 'candidate' ? 'The agent found too little evidence' : one.assessment ? (one.assessment.kind === 'solved' ? 'You found it already solved' : 'You found too little evidence') : 'Candidate, waiting for your check'), one.reviewed.question && h('small.clip', { title: one.reviewed.question }, `You asked: ${one.reviewed.question}`)), h('span.line-end', time(one.received, day)))) })))
  // One bar for the choice: which reports, and the way on.
  const bar = () => {
    const chosen = reports().filter(one => picked.has(one.id)), known = topic.analyses.filter(one => !one.local && one.current && String([...one.reviewed.selection.ids].sort()) === String(chosen.map(one => one.id).sort()))
    const share = () => { draft.topic = { ...(draft.topic?.topic === topic.topic && draft.topic), topic: topic.topic, revision: topic.revision, reports: chosen }; ctx.go(`/runs/new?topic=${encodeURIComponent(topic.topic)}`) }
    const text = (title, note) => h('div.action-text', h('h2', title), h('p.small', note))
    if (topic.partial) return h('section.action-bar', { 'aria-label': 'Your choice' }, moved && say('The search changed, so your choice was cleared.', { kind: 'alert' }), text('Finish the search first', 'You can choose reports when both sources have answered. Then no newer report is left out.'),
      view === 'complete' && !topic.stopped && !topic.interrupted && !topic.unsaved && h('div.row-btns', button(kept().length ? `Try ${words(missing())} again` : 'Try both again', resume, { kind: 'main', keep: 'finish' })))
    if (current().leads.length < 2) return h('section.action-bar', { 'aria-label': 'Your choice' }, text('Not enough for an idea', 'Only one independent report was found. Two people can share a need, one cannot show it.'), h('div.row-btns', go('Try other words', `/discover?topic=${encodeURIComponent(topic.topic)}`, { kind: 'main' })))
    return h('section.action-bar', { 'aria-label': 'Your choice' }, limit && say('Three reports at most. Remove one to choose another.'), moved && say('The search changed, so your choice was cleared. Choose again from the new reports.', { kind: 'alert' }),
      known.length > 0 && say(`You already have ${known.length > 1 ? `${known.length} results` : 'a result'} for exactly these reports. Another question gets its own result.`, { actions: go(known.length > 1 ? 'Open the newest' : 'Open that result', `${path(topic.topic)}/${known[0].reference}`, { kind: 'slim' }) }),
      text('Which describe the same need?', !chosen.length ? 'Optional agent review: choose two or three reports from different people.' : chosen.length === 1 ? 'Choose a second, independent report.' : 'You see the exact text before you share it.'),
      h('div.row-btns', button('Continue', share, { kind: 'main', 'aria-disabled': String(chosen.length < 2), keep: 'continue', ...(chosen.length < 2 && { onclick: () => { hinted = true; notice(chosen.length ? 'One report is not enough. Choose a second, independent one.' : 'Choose two or three reports first.', { glyph: 'info' }) } }) })),
      chosen.length > 0 && h('ul.chips', { 'aria-label': `${chosen.length} of 3 reports chosen` }, chosen.map(one => h('li.chip', h('span.clip', { title: one.title }, one.title), button('', () => { picked.delete(one.id); limit = false; draw(); focus(root.querySelector('.chip .btn, [data-keep="continue"]')) }, { kind: 'slim icon', glyph: 'close', name: `Remove ${one.title}` })))))
  }
  const proposals = () => {
    const options = topic.proposals ?? [], changed = topic.changed ?? []
    if (topic.schedule?.pending) return say('Review your scheduled search before using its reports. The results below are from your last approved search.', { actions: go('Review new reports', `/schedule/discover/${encodeURIComponent(topic.topic)}`, { kind: 'main' }) })
    if (topic.partial || current().leads.length < 2) return null
    if (!options.length) return say([topic.unchanged ? 'No new evidence. ' : 'No fresh pair described the same task in enough detail. ', link('Refine topic', `/discover?topic=${encodeURIComponent(topic.topic)}`), ' with an action like “export highlights”, or pick two reports for optional agent review.'], { title: 'No new local proposal' })
    return card('Local proposals', { note: 'Rule matches, not verified needs', kind: 'suggestions' }, options.map(one => {
      const { reply, reviewed, reference } = one
      const fresh = reviewed.reports.some(report => changed.includes(report.id))
      const earlier = topic.analyses.some(old => old.local && old.reply.title === reply.title)
      return h('article.suggestion', h('div', h('h3', reply.title), h('p', reply.proposal),
        h('div.clues.small', earlier ? 'More evidence for a previous proposal' : 'Based on two reports',
          reviewed.reports.map(report => outside(`${fresh && changed.includes(report.id) ? 'New evidence: ' : ''}${report.id.startsWith('hn:') ? 'Ask HN' : 'GitHub'}, ${day(report.published)}`, report.url)))),
      go('Review proposal', `${path(topic.topic)}/${reference}`, { kind: 'main', 'aria-label': `Review proposal: ${reply.title}` }))
    }))
  }
  const main = () => {
    const now = current(), older = topic.partial && topic.complete, ended = topic.stopped ? 'stopped' : topic.interrupted ? 'interrupted' : topic.unsaved ? 'unsaved' : null, some = kept().length > 0, had = words(kept())
    const head = { crumb: back('Discover', '/discover'), mark: badge({}, true), title: topic.topic, acts: [button('Remove topic', () => removal('topic', topic.topic, topic.topic, () => ctx.go('/discover')), { glyph: 'trash', kind: 'quiet' }), go('Set a schedule', `/schedule/discover/${encodeURIComponent(topic.topic)}?set=1`, { glyph: 'calendar' }), button('Search again', () => search(false), { glyph: 'again' })] }
    if (!topic.complete && ended && !early) return frame(head, h('section.card', empty(ended === 'stopped' ? 'stop' : 'alert', { stopped: 'You stopped this search', interrupted: 'NeedHound restarted during this search', unsaved: 'This search was not saved' }[ended],
      ended === 'unsaved' ? topic.unsaved : !some ? 'Nothing was collected.' : ended === 'stopped' ? `${had} had finished, and its reports are kept. Search again to add ${words(missing())}.` : `${had} finished and is kept. Approve the search again to go on from there.`,
      button('Review the search', resume, { kind: 'main' }), topic.partial?.leads.length > 0 && button(`Show ${count(topic.partial.leads.length, 'report')} from ${had}`, () => turn('partial')))), earlier())
    head.note = coverage()
    const failed = SOURCES.filter(([key]) => now[key]?.error), both = failed.length === 2, limited = failed.some(([key]) => WHY[now[key].error]?.startsWith('refused'))
    const complete = () => older && button(`Show the complete search from ${at(topic.complete.github.checked)}`, () => turn('complete'), { kind: 'quiet' })
    const swap = () => view === 'partial' ? complete() : topic.partial?.leads.length > 0 && button('Show the newer reports', () => turn('partial'), { kind: 'quiet' })
    const notes = [
      ended === 'interrupted' && say(`NeedHound restarted during a newer search. ${some ? `${had} had finished and is kept. Approve it again to go on from there.` : 'No source had finished.'}`, { kind: 'alert', actions: [button(some ? 'Continue the search' : 'Review the search', resume), swap()] }),
      ended === 'stopped' && say(some ? `You stopped a newer search. ${had} had finished and is kept.` : 'You stopped a newer search before a source finished.', { actions: [button(some ? 'Continue the search' : 'Review the search', resume), swap()] }),
      ended === 'unsaved' && say(topic.unsaved, { kind: 'alert', title: 'A newer search was not saved', actions: [button('Review the search', resume), swap()] }),
      !ended && failed.length > 0 && say(`${both ? 'Neither source answered, so there is nothing new to show.' : `${failed[0][1]} failed, so this search is not complete.${now.leads.length ? ' The reports below come from the other source.' : ''}`}${limited ? ' Wait a few minutes before you try again.' : ''}`, { kind: 'alert', actions: [button(both ? 'Try both again' : `Try ${failed[0][1]} again`, () => search(true)), complete()] }),
      !ended && older && view === 'complete' && say(`This is the last complete search. A newer one from ${at((topic.partial.ask ?? topic.partial.github).checked)} is not complete.`, { actions: button('Show the newer search', () => turn('partial')) })].filter(Boolean)
    if (!now.leads.length) {
      const checked = !failed.length && now.github && now.ask
      return frame(head, notes, !both && h('section.card', checked ? empty('search', 'No matching reports', `Checked ${at(now.github.checked)}: the 10 GitHub issues and the 20 Ask HN posts that match these words best. This does not mean nobody has the problem. Try fewer or simpler words.`, go('Try another topic', `/discover?topic=${encodeURIComponent(topic.topic)}`, { kind: 'main' }))
        : empty('search', 'No matching reports so far', 'The search is not complete, so there may be more.')), earlier())
    }
    if (!narrow.matches) opened = Math.min(opened ?? 0, now.leads.length - 1)
    const keys = event => { const at = event.target.dataset?.lead; if (at == null) return; const step = { ArrowDown: 1, ArrowUp: -1 }[event.key], next = step && root.querySelector(`[data-lead="${Number(at) + step}"]`); if (next) { event.preventDefault(); narrow.matches ? focus(next) : show(Number(at) + step) } }
    const walk = (glyph, name, by, off) => h('button.btn.icon.slim', { type: 'button', disabled: off, 'aria-label': name, title: name, 'data-keep': name, onclick: () => { opened += by; draw() } }, icon(glyph))
    return frame({ ...head, kind: 'results' }, notes, proposals(), h('div.reports',
      h('section.card.leads', h('header.card-head', h('h2', count(now.leads.length, 'separate report'))), h('ol', { onkeydown: keys }, now.leads.map(leadRow)), bar()),
      h('div.reports-side', !narrow.matches && h('section.card', { 'aria-label': 'Open report' }, h('header.card-head', h('h2', 'Report'), h('span.card-note', `${opened + 1} of ${now.leads.length}`), h('div.card-more', walk('up', 'Previous report', -1, opened < 1), walk('down', 'Next report', 1, opened >= now.leads.length - 1))), reading(now.leads[opened], opened)), earlier())))
  }
  const page = () => topic.stage ? collecting() : main()
  const draw = () => redraw(root, page())
  const draw0 = () => { put(root, page()); root.querySelector('h1')?.focus({ preventScroll: true }) }
  ctx.changed = async () => {
    const was = topic.stage, next = await get(route(topic.topic)).catch(error => { if (error.status === 404) ctx.reload() })
    if (!next || JSON.stringify(next) === JSON.stringify(topic)) return
    await reload()
    if (was && !topic.stage && !reviewing && (root.contains(document.activeElement) || document.activeElement === document.body)) root.querySelector('h1')?.focus({ preventScroll: true })
  }
  const turned = () => root.isConnected ? topic.stage || !root.querySelector('.results') || draw() : narrow.removeEventListener('change', turned)
  narrow.addEventListener('change', turned)
  put(root, page())
  if (again === 'search') search(false)
  return root
}
