import { h, put, button, go, act, link, back, outside, icon, time, say, field, notice, badge, said, redraw, waiting, dialog, focus } from '../ui.js'
import { get, prepare, approve, cancel } from '../api.js'
import { need, refresh, store } from '../state.js'
import { gate, crossing } from '../gates.js'
import { draft } from '../draft.js'
import { river } from './home.js'
import { removal } from '../removal.js'
import { at, count, day, list as words } from '../format.js'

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
  const service = (name, text, limit, skipped) => h('li', h('div.tick.is-fixed', icon(skipped ? 'close' : 'topic', 22), h('span.strong', name), h('span.aside', skipped ? 'Not contacted' : limit), h('span.more-text', skipped ? 'This source finished last time, so its reports are kept.' : text)))
  const draw = () => put(root, crossing([
    button(from, () => { cancel('/public/discover', current).catch(() => {}); onback() }, { kind: 'quiet back', glyph: 'left' }),
    h('div.side-head', h('h1', { tabindex: -1 }, plan.retry ? 'Try the failed source again' : known ? `Search again for “${plan.topic}”` : `Search for “${plan.topic}”`), h('p.lead', plan.retry ? 'Only the source that failed is contacted.' : 'This is everything that would leave your computer.')),
    trouble && say(trouble, { kind: 'alert', actions: button('Prepare it again', async () => { try { current = await prepare('/public/discover', { topic: plan.topic, retry: plan.retry }); trouble = null; draw() } catch (error) { notice(error.message, { kind: 'alert' }) } }) }),
    h('div.sheet.is-short', h('ul.ticks',
      service('GitHub issues', [h('span.mono.query', plan.query ?? ''), 'The newest 10 public issues for these words.'], 'api.github.com', !plan.query),
      service('Ask HN', 'The first 12 posts of the public Ask HN list. NeedHound looks for your topic in them on this computer, so Ask HN never receives it.', 'hacker-news.firebaseio.com', !plan.ask))),
    h('p.small.soft', 'Both services see your IP address, as with any website. NeedHound sends no name, account or project.')],
  [known ? gate('open', 'You searched this before', h('p.soft', known)) : null,
    gate('now', plan.retry ? 'Contact the source once' : 'Search once', [h('p', 'It takes a few seconds, or over two minutes if a service is slow. You can stop it.'), h('div.row-btns', button(plan.retry ? 'Try again once' : 'Search once', send, { kind: 'main', keep: 'send', disabled: Boolean(trouble) }), button('Cancel', () => { cancel('/public/discover', current).catch(() => {}); onback() }, { kind: 'quiet' }))]),
    gate('later', 'Choose reports to share', h('p', 'Nothing goes to an agent with this step.')), gate('later', 'Allow one result back', null, { back: true }), gate('later', 'Check the gap yourself', h('p', 'Only you can turn a result into an idea.'), { back: true })]))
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
  const outcome = one => {
    const found = store.library.ideas.filter(raw => raw.analysis?.reviewed.selection.topic === one.topic)
    if (found.length) return [found[0].analysis.reply.title, `/ideas/${found[0].id}`, found.length > 1 && `and ${count(found.length - 1, 'more idea', 'more ideas')}`]
    return null
  }
  const row = one => {
    const idea = outcome(one)
    return h('li.row.cols', h('div.row-near.near.cd', badge({}), h('div.row-need', h('p', h('a.topic-link', { href: path(one.topic), 'data-keep': one.topic }, one.topic)), h('small', one.checked ? `${count(one.leads, 'lead')}, ${at(one.checked)}` : 'Not finished', one.partial && ', one source failed', one.scheduled && ', on a schedule')), h('span.trail', { class: !idea && 'is-short', 'aria-hidden': 'true' }), !idea && h('span.stop', { 'aria-hidden': 'true' })),
      h('div.row-gap.cd', idea && [h('span.stones', { 'aria-hidden': 'true' })]), h('div.row-idea.far', idea ? h('div.row-main', h('a.row-title.is-flat.sign', { href: idea[1], 'data-keep': idea[1] }, h('span', idea[0])), idea[2] && h('p.row-sub', idea[2])) : h('p.no-idea', one.pending ? 'New reports are waiting for you' : one.leads < 2 ? 'One report is not enough for an idea' : one.analyses ? 'No idea from this search yet' : 'Not looked at with an agent yet')))
  }
  const page = () => h('div.map.discover', river(), h('div.discover-top', h('form.discover-form.near', { onsubmit: submit }, h('h1', { tabindex: -1 }, 'Find a need worth a new project'), h('p.lead', 'NeedHound looks for people who report the same problem in public.'), topic, h('div.row-btns', h('button.btn.main', { type: 'submit', 'data-keep': 'review' }, 'Review the search'), h('span.small.faint', 'Nothing is sent yet.'))),
    h('div'), h('ol.how.far', [['Two or more people', 'describe the same problem in their own words.'], ['Your agent compares', 'their reports with the closest existing tool.'], ['You check the gap', 'before it becomes an idea.']].map(([one, two], index) => h('li', h('b.nums', String(index + 1)), h('p', h('span.strong', one), ' ', h('span.soft', two)))))),
  list.length ? [h('div.cols.map-head', h('h2', 'Your topics'), h('p'), h('h2', 'Where they led')), h('ul.rows', list.map(row))] : h('div.cols.map-head', h('p.soft', 'Your topics stay here after the first search.')))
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

  const STAGE = { waiting: 'Waiting', checking: 'Checking now', done: 'Done', failed: 'Failed' }
  const collecting = () => { const { stage } = topic; return h('div.plain', back('Discover', '/discover'), h('div.run-top', h('h1', { tabindex: -1 }, `Searching for “${topic.topic}”`), h('p.lead', 'You can leave this screen. The search goes on, and the result waits here.'),
    h('ol.stages', { 'aria-live': 'polite' }, [['GitHub issues', stage.github], ['Ask HN', stage.ask]].map(([name, state]) => h('li', { class: { waiting: 'is-never', checking: 'is-live', done: 'is-done', failed: 'is-stop' }[state] }, h('span.strong', name), state === 'checking' ? waiting('Checking now') : h('span.small', STAGE[state]))), h('li.is-never', h('span.strong', 'Group the reports'), h('span.small', 'On this computer'))),
    h('div.row-btns', button('Stop', stop, { glyph: 'stop' })), h('p.small.faint', 'If you stop, the sources that finished are kept.'))) }

  const reports = () => current().leads.flat()
  const toggle = (report, lead, on) => {
    if (on && picked.size >= 3) { limit = true; draw(); return }
    limit = false; for (const other of lead) picked.delete(other.id)
    if (on) picked.add(report.id)
    draw()
  }
  const origin = report => report.id.startsWith('github') ? ['GitHub issue', report.id.replace('github:', '')] : ['Ask HN', null]
  const leadRow = (lead, index) => {
    const report = lead.find(one => picked.has(one.id)) ?? lead[0], on = picked.has(report.id), wide = opened === index, id = `lead-${index}`
    const full = one => h('div.report', lead.length > 1 && [h('p.strong', one.title), h('p.small.faint', origin(one).filter(Boolean).join(', '), ', ', time(one.published, day))], h('p.soft', one.excerpt), one.excerpt.endsWith('…') && h('p.small.faint', 'The excerpt is cut here. Open the original for the rest.'), h('p', outside('Open the original', one.url)), lead.length > 1 && h('label.pick', h('input.box', { type: 'radio', name: id, checked: picked.has(one.id), onchange: () => toggle(one, lead, true) }), h('span', 'Use this report')))
    return h('li.tip.cd', { class: [on && 'is-on', wide && 'is-wide'].filter(Boolean).join(' ') },
      current().leads.length < 2 ? h('span') : h('label.lead-tick', h('input.box', { type: 'checkbox', checked: on, 'data-keep': `pick-${index}`, onchange: event => toggle(report, lead, event.target.checked), 'aria-label': `Choose: ${report.title}` })),
      h('div.lead-text', h('h3', h('button.lead-open', { type: 'button', 'aria-expanded': String(wide), 'aria-controls': id, 'data-keep': `open-${index}`, 'data-lead': index, onclick: () => { opened = wide ? null : index; draw() } }, lead[0].title)),
        h('p.small.faint', origin(report).filter(Boolean).join(', '), ', ', time(report.published, day), lead.length > 1 && `. ${lead.length} reports of one incident count as one`),
        wide ? h('div.lead-full', { id }, lead.length > 1 && h('p.small', 'Grouped because the reports link to each other or share the same words. An idea needs separate people.'), lead.map(full), h('div.row-btns', index > 0 && button('Previous lead', () => { opened = index - 1; draw(); focus(root.querySelector(`[data-lead="${opened}"]`)) }, { kind: 'slim', glyph: 'up' }), index < current().leads.length - 1 && button('Next lead', () => { opened = index + 1; draw(); focus(root.querySelector(`[data-lead="${opened}"]`)) }, { kind: 'slim', glyph: 'down' }), button('Close', () => { opened = null; draw(); focus(root.querySelector(`[data-lead="${index}"]`)) }, { kind: 'slim quiet' })))
          : h('p.lead-cut', { id }, report.excerpt)),
      h('span.lead-trail', { 'aria-hidden': 'true' }, h('span.trail'), !on && h('span.stop')))
  }
  const coverage = () => { const now = current(), part = (name, unit, source) => h('li', { class: source.error && 'is-bad' }, icon(source.error ? 'alert' : 'check', 18), h('span', !source.error?.startsWith(name) && [h('span.strong', name), ' '], source.error ? source.error : `${count(source.count, unit)}, ${at(source.checked)}`)); return h('ul.coverage', part('GitHub', 'issue', now.github), part('Ask HN', 'post', now.ask), topic.unchanged && h('li', icon('info', 18), 'Same reports as last time')) }

  const tray = () => {
    const chosen = reports().filter(one => picked.has(one.id)), leads = current().leads.length, known = topic.analyses.find(one => String([...one.reviewed.selection.ids].sort()) === String(chosen.map(one => one.id).sort()))
    const share = () => { draft.topic = { topic: topic.topic, revision: topic.revision, reports: chosen }; ctx.go(`/runs/new?topic=${encodeURIComponent(topic.topic)}`) }
    const need = leads < 2
    return h('section.tray', h('h2', { id: 'tray' }, need ? 'Not enough for an idea' : 'Which describe the same need?'),
      h('p.soft', need ? 'Only one independent report was found. Two people can share a need, one cannot show it.' : 'Choose two or three reports from different people.'),
      need && h('div.row-btns', go('Try other words', `/discover?topic=${encodeURIComponent(topic.topic)}`, { kind: 'main' })),
      !need && h('ol.slots', [0, 1, 2].map(index => h('li', { class: chosen[index] ? 'is-full' : index === 2 ? 'is-extra' : '' }, chosen[index] ? [h('span.clip', chosen[index].title), button('', () => { picked.delete(chosen[index].id); draw() }, { kind: 'slim icon', glyph: 'close', name: `Remove ${chosen[index].title}` })] : index === 0 ? 'First report' : index === 1 ? 'A second, independent report' : 'A third, if it helps'))),
      limit && say('Three reports at most. Remove one to choose another.', { glyph: 'info' }),
      moved && say('The search changed, so your choice was cleared. Choose again from the new reports.', { kind: 'alert' }),
      known ? say('You already have a result for exactly these reports.', { actions: go('Open that result', `${path(topic.topic)}/${known.reference}`) }) : null,
      !need && h('div.row-btns', button('Continue', share, { kind: 'main', 'aria-disabled': String(chosen.length < 2), keep: 'continue', ...(chosen.length < 2 && { onclick: () => notice(chosen.length ? 'One report is not enough. Choose a second, independent one.' : 'Choose two or three reports first.', { glyph: 'info' }) }) }), h('span.small.faint', 'You see the exact text first.')),
      topic.analyses.length > 0 && h('div.led', h('h2', 'Where earlier choices led'), h('ul', topic.analyses.map(one => { const made = store.library.ideas.find(raw => raw.id === one.idea_id); return h('li', h('a.sign', { href: made ? `/ideas/${made.id}` : `${path(topic.topic)}/${one.reference}`, class: made ? 'is-on' : one.reply.kind === 'candidate' && !one.assessment ? 'is-open' : 'is-off', 'data-keep': one.reference }, one.reply.title ?? 'No idea'), h('p.small.faint', made ? 'Your idea' : one.reply.kind !== 'candidate' ? 'The agent found too little evidence' : one.assessment ? (one.assessment.kind === 'solved' ? 'You found it already solved' : 'You found too little evidence') : 'Candidate, waiting for your check', ', ', time(one.received, at))) }))))
  }
  const main = () => {
    const now = current(), newer = topic.partial && topic.complete, both = now?.github.error && now?.ask.error, more = h('div.row-btns', button('Search again', () => search(false), { glyph: 'again' }), go('Set a schedule', `/schedule/discover/${encodeURIComponent(topic.topic)}?set=1`, { glyph: 'clock', kind: 'quiet' }), button('Remove', () => removal('topic', topic.topic, topic.topic, () => ctx.go('/discover')), { kind: 'quiet', glyph: 'trash' }))
    const head = h('div.topic-head', back('Discover', '/discover'), h('h1', { tabindex: -1 }, topic.topic), more)
    if (!now) return h('div.plain', head, h('div.empty', h('p.sign.is-off', topic.stopped ? 'You stopped this search' : topic.interrupted ? 'NeedHound restarted during this search' : 'No search has finished'), h('p.lead', topic.interrupted ? `${words(topic.interrupted)} finished and is kept. Approve the search again to go on from there.` : topic.stopped?.github ? 'GitHub had finished, and its reports are kept. Search again to add Ask HN.' : 'Nothing was collected.'), button('Review the search', () => search(false), { kind: 'main' })))
    const failed = [now.github.error && 'GitHub', now.ask.error && 'Ask HN'].filter(Boolean)
    const notes = [
      topic.interrupted && say(`NeedHound restarted during a newer search. ${words(topic.interrupted)} had finished and is kept. Approve it again to go on from there.`, { kind: 'alert', actions: button('Continue the search', () => search(false)) }),
      topic.stopped && say('You stopped a newer search. The sources that had finished are kept.', { actions: button('Search again', () => search(false)) }),
      failed.length > 0 && say(both ? 'Neither source answered, so there is nothing new to show.' : `${failed[0]} failed, so this search is not complete. The reports below come from the other source.`, { kind: 'alert', actions: [button(both ? 'Try both again' : `Try ${failed[0]} again`, () => search(true)), newer && view === 'partial' && button(`Show the complete search from ${at(topic.complete.github.checked)}`, () => { view = 'complete'; picked.clear(); opened = null; draw() }, { kind: 'quiet' })] }),
      newer && view === 'complete' && say(`This is the last complete search. A newer one from ${at(topic.partial.ask.checked)} is not complete.`, { actions: button('Show the newer search', () => { view = 'partial'; picked.clear(); opened = null; draw() }) })].filter(Boolean)
    if (!now.leads.length) return h('div.plain', head, coverage(), notes, !both && h('div.empty', h('p.sign.is-off', 'No matching reports'), h('p.lead', `NeedHound looked at ${count(now.github.count, 'GitHub issue')} and ${count(now.ask.count, 'Ask HN post')} on ${at(now.github.checked)}. This does not mean nobody has the problem. Try fewer or simpler words.`), go('Try another topic', `/discover?topic=${encodeURIComponent(topic.topic)}`, { kind: 'main' })))
    return h('div.map.results', river(), h('div.results-head', head, coverage(), notes), h('div.results-grid', h('section.leads.near', h('h2', count(now.leads.length, 'lead')), h('ol', { onkeydown: event => { const at = event.target.dataset?.lead; if (at == null) return; const step = { ArrowDown: 1, ArrowUp: -1 }[event.key], next = step && root.querySelector(`[data-lead="${Number(at) + step}"]`); if (next) { event.preventDefault(); focus(next) } } }, now.leads.map(leadRow))), h('div.results-water'), h('div.far.results-far', tray())))
  }
  const page = () => topic.stage ? collecting() : main()
  const draw = () => redraw(root, page())
  const draw0 = () => { put(root, page()); root.querySelector('h1')?.focus({ preventScroll: true }) }
  ctx.changed = async () => { if (topic.stage || store.state.collecting.includes(topic.topic)) { const was = topic.stage; await reload(); if (was && !topic.stage) root.querySelector('h1')?.focus({ preventScroll: true }) } else { const next = await get(`/public/discover/${encodeURIComponent(topic.topic)}`); if (next.revision !== topic.revision) reload() } }
  put(root, page())
  if (again === 'search') search(false)
  return root
}
