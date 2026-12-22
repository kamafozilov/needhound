import { h, put, button, go, act, link, back, outside, icon, time, say, field, notice, badge, said, redraw, waiting, dialog, focus, quietNotice } from '../ui.js'
import { get, prepare, approve, cancel } from '../api.js'
import { need, refresh, store } from '../state.js'
import { gate, crossing, RETURN } from '../gates.js'
import { draft } from '../draft.js'
import { river } from './home.js'
import { removal } from '../removal.js'
import { at, count, day, list as words } from '../format.js'

export const section = 'discover'
export const title = data => data.topic?.topic ?? 'Discover'
const path = topic => `/discover/${encodeURIComponent(topic)}`
const route = topic => `/public/discover/${encodeURIComponent(topic)}`
const TOPIC = /^[A-Za-z0-9 -]{1,64}$/
const SOURCES = [['github', 'GitHub'], ['ask', 'Ask HN']]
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
  const text = now.unsaved ? `The search for “${topic}” could not be saved.` : now.partial ? `The search for “${topic}” is not complete.` : `The search for “${topic}” is finished.`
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
  const service = (name, text, limit, skipped) => h('li', h('div.tick.is-fixed', icon(skipped ? 'close' : 'topic', 22), h('span.strong', name), h('span.aside', skipped ? 'Not contacted' : limit), h('span.more-text', skipped ? 'Its reports from last time are kept.' : text)))
  const draw = () => put(root, crossing([
    button(from, () => { cancel('/public/discover', current).catch(() => {}); onback() }, { kind: 'quiet back', glyph: 'left' }),
    h('div.side-head', h('h1', { tabindex: -1 }, plan.retry ? (!one ? 'Try both sources again' : failed ? 'Try the failed source again' : `Search only ${one}`) : known ? `Search again for “${plan.topic}”` : `Search for “${plan.topic}”`), h('p.lead', one ? (failed ? 'Only the source that failed is contacted.' : 'The other source finished last time, and its reports are kept.') : 'This is everything that would leave your computer.')),
    store.state.run?.target.kind === 'topic' && store.state.run.target.id === plan.topic && say('An agent has a run open for reports of this topic. A new search ends that run, and no result can come back from it.', { actions: go('Open that run', `/runs/${store.state.run.id}`) }),
    trouble && say(trouble, { kind: 'alert', actions: button('Prepare it again', async () => { try { current = await prepare('/public/discover', { topic: plan.topic, retry: plan.retry }); trouble = null; draw() } catch (error) { notice(error.message, { kind: 'alert' }) } }) }),
    h('div.sheet.is-short', h('ul.ticks',
      service('GitHub issues', [h('span.mono.query', plan.query ?? ''), 'The newest 10 public issues for these words.'], 'api.github.com', !plan.query),
      service('Ask HN', 'The first 12 posts of the public Ask HN list. NeedHound looks for your topic in them on this computer, so Ask HN never receives it.', 'hacker-news.firebaseio.com', !plan.ask))),
    h('p.small.soft', 'Both services see your IP address, as with any website. NeedHound sends no name, account or project.')],
  [known ? gate('open', 'You searched this before', h('p.soft', known)) : null,
    gate('now', one ? `Contact ${one} once` : 'Search once', [h('p', 'It takes a few seconds, or over two minutes if a service is slow. You can stop it.'), h('div.row-btns', button(plan.retry ? 'Try again once' : 'Search once', send, { kind: 'main', keep: 'send', disabled: Boolean(trouble) }), button('Cancel', () => { cancel('/public/discover', current).catch(() => {}); onback() }, { kind: 'quiet' }))]),
    gate('later', 'Choose reports to share', h('p', 'Nothing goes to an agent with this step.')), RETURN(), gate('later', 'Check the gap yourself', h('p', 'Only you can turn a result into an idea.'), { back: true })]))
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
  const outcome = one => {
    const found = store.library.ideas.filter(raw => raw.analysis?.reviewed.selection.topic === one.topic)
    if (found.length) return [found[0].analysis.reply.title, `/ideas/${found[0].id}`, found.length > 1 && `and ${count(found.length - 1, 'more idea', 'more ideas')}`]
    return null
  }
  const row = one => {
    const idea = outcome(one), live = store.state.collecting.includes(one.topic)
    return h('li.row.cols', h('div.row-near.near.cd', badge({}), h('div.row-need', h('p', h('a.topic-link', { href: path(one.topic), 'data-keep': one.topic }, one.topic)), h('small', live ? 'Searching now' : one.checked ? `${count(one.leads, 'separate report')}, ${at(one.checked)}` : 'Not finished', !live && one.failed.length > 0 && `, ${words(one.failed)} failed`, !live && one.unfinished && one.checked && ', a newer search did not finish', one.scheduled && ', on a schedule')), h('span.trail', { class: !idea && 'is-short', 'aria-hidden': 'true' }), !idea && h('span.stop', { 'aria-hidden': 'true' })),
      h('div.row-gap.cd', idea && [h('span.stones', { 'aria-hidden': 'true' })]), h('div.row-idea.far', idea ? h('div.row-main', h('a.row-title.is-flat.sign', { href: idea[1], 'data-keep': idea[1] }, h('span', idea[0])), idea[2] && h('p.row-sub', idea[2])) : h('p.no-idea', live ? 'Not finished yet' : one.pending ? 'New reports are waiting for you' : one.partial || !one.checked ? 'The search is not complete yet' : !one.leads ? 'No matching reports' : one.leads < 2 ? 'One report is not enough for an idea' : one.analyses ? 'No idea from this search yet' : 'Not looked at with an agent yet')))
  }
  const page = () => h('div.map.discover', river(), h('div.discover-top', h('form.discover-form.near', { onsubmit: submit }, h('h1', { tabindex: -1 }, 'Find a need worth a new project'), h('p.lead', 'NeedHound looks for people who report the same problem in public.'), topic, h('div.row-btns', h('button.btn.main', { type: 'submit', 'data-keep': 'review' }, 'Review the search'), h('span.small.faint', 'Nothing is sent yet.'))),
    h('div'), h('ol.how.far', [['Two or more people', 'describe the same problem in their own words.'], ['Your agent compares', 'their reports with the closest existing tool.'], ['You check the gap', 'before it becomes an idea.']].map(([one, two], index) => h('li', h('b.nums', String(index + 1)), h('p', h('span.strong', one), ' ', h('span.soft', two)))))),
  list.length ? [h('div.cols.map-head', h('h2', 'Your topics'), h('p'), h('h2', 'Where they led')), h('ul.rows', list.map(row))] : h('div.cols.map-head', h('p.soft', 'Your topics stay here after the first search.')))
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
  const show = next => { view = next; early = next === 'partial'; picked.clear(); opened = null; draw() }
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

  const STAGE = { waiting: 'Waiting', checking: 'Checking now', done: 'Done', failed: 'Failed' }
  const collecting = () => { const { stage } = topic; return h('div.plain', back('Discover', '/discover'), h('div.run-top', h('h1', { tabindex: -1 }, `Searching for “${topic.topic}”`), h('p.lead', 'You can leave this screen. The search goes on, and the result waits here.'),
    h('ol.stages', { 'aria-live': 'polite' }, SOURCES.map(([key, source]) => [key === 'github' ? 'GitHub issues' : source, stage[key], topic.partial?.[key], source]).map(([name, state, found, source]) => h('li', { class: { waiting: 'is-never', checking: 'is-live', done: 'is-done', failed: 'is-stop' }[state] }, h('span.strong', name), state === 'checking' ? waiting('Checking now') : h('span.small', !found || state === 'waiting' ? STAGE[state] : found.error ? failure(source, found.error) : `Done, ${count(found.count, 'report')}`))), h('li.is-never', h('span.strong', 'Group the reports'), h('span.small', 'On this computer'))),
    h('div.row-btns', button('Stop', stop, { glyph: 'stop' })), h('p.small.faint', 'If you stop, the sources that finished are kept.'))) }

  const reports = () => current().leads.flat()
  const toggle = (report, lead, on) => {
    if (hinted) { hinted = false; quietNotice() }
    if (on && picked.size >= 3) { limit = true; draw(); return }
    limit = false; for (const other of lead) picked.delete(other.id)
    if (on) picked.add(report.id)
    draw()
  }
  const origin = report => { const [, owner, name, , number] = new URL(report.url).pathname.split('/'); return report.id.startsWith('github') ? `GitHub issue, ${owner}/${name}#${number}` : 'Ask HN' }
  const leadRow = (lead, index) => {
    const report = lead.find(one => picked.has(one.id)) ?? lead[0], on = picked.has(report.id), wide = opened === index, id = `lead-${index}`
    const full = one => h('div.report', lead.length > 1 && [h('p.strong', one.title), h('p.small.faint', origin(one), ', ', time(one.published, day))], h('p.soft', one.excerpt), one.excerpt.endsWith('…') && h('p.small.faint', 'The excerpt is cut here. Open the original for the rest.'), h('p', outside('Open the original', one.url)), lead.length > 1 && !topic.partial && current().leads.length > 1 && h('label.pick', h('input.box', { type: 'radio', name: id, checked: picked.has(one.id), onchange: () => toggle(one, lead, true) }), h('span', 'Use this report')))
    return h('li.tip.cd', { class: [on && 'is-on', wide && 'is-wide'].filter(Boolean).join(' ') },
      topic.partial || current().leads.length < 2 ? h('span') : h('label.lead-tick', h('input.box', { type: 'checkbox', checked: on, 'data-keep': `pick-${index}`, onchange: event => toggle(report, lead, event.target.checked), 'aria-label': `Choose: ${report.title}` })),
      h('div.lead-text', h('h3', h('button.lead-open', { type: 'button', 'aria-expanded': String(wide), 'aria-controls': id, 'data-keep': `open-${index}`, 'data-lead': index, onclick: () => { opened = wide ? null : index; draw() } }, lead[0].title)),
        h('p.small.faint', origin(report), ', ', time(report.published, day), lead.length > 1 && `. ${lead.length} reports of one incident count as one`),
        wide ? h('div.lead-full', { id }, lead.length > 1 && h('p.small', 'Grouped because the reports link to each other or share the same words. An idea needs separate people.'), lead.map(full), h('div.row-btns', index > 0 && button('Previous report', () => { opened = index - 1; draw(); focus(root.querySelector(`[data-lead="${opened}"]`)) }, { kind: 'slim', glyph: 'up' }), index < current().leads.length - 1 && button('Next report', () => { opened = index + 1; draw(); focus(root.querySelector(`[data-lead="${opened}"]`)) }, { kind: 'slim', glyph: 'down' }), button('Close', () => { opened = null; draw(); focus(root.querySelector(`[data-lead="${index}"]`)) }, { kind: 'slim quiet' })))
          : h('p.lead-cut', { id }, report.excerpt)),
      h('span.lead-trail', { 'aria-hidden': 'true' }, h('span.trail'), !on && h('span.stop')))
  }
  const coverage = () => {
    const now = current(), part = ([key, name]) => { const source = now[key]; return h('li', { class: source?.error && 'is-bad' }, icon(!source ? 'info' : source.error ? 'alert' : 'check', 18), h('span', !source ? `${name} was not finished` : source.error ? failure(name, source.error) : [h('span.strong', name), ` ${count(source.count, 'report')}, ${at(source.checked)}`])) }
    return h('ul.coverage', SOURCES.map(part), topic.unchanged && now === topic.complete && h('li', icon('info', 18), 'Same reports as last time'))
  }

  const tray = () => {
    const chosen = reports().filter(one => picked.has(one.id)), leads = current().leads.length, known = topic.analyses.filter(one => one.current && String([...one.reviewed.selection.ids].sort()) === String(chosen.map(one => one.id).sort()))
    const share = () => { draft.topic = { ...(draft.topic?.topic === topic.topic && draft.topic), topic: topic.topic, revision: topic.revision, reports: chosen }; ctx.go(`/runs/new?topic=${encodeURIComponent(topic.topic)}`) }
    const need = leads < 2, unfinished = Boolean(topic.partial)
    if (unfinished) return h('section.tray', h('h2', { id: 'tray' }, 'Finish the search first'), h('p.soft', 'You can choose reports when both sources have answered. Then no newer report is left out.'), moved && say('The search changed, so your choice was cleared.', { kind: 'alert' }), view === 'complete' && !topic.stopped && !topic.interrupted && !topic.unsaved && h('div.row-btns', button(kept().length ? `Try ${words(missing())} again` : 'Try both again', resume, { kind: 'main', keep: 'finish' })))
    return h('section.tray', h('h2', { id: 'tray' }, need ? 'Not enough for an idea' : 'Which describe the same need?'),
      h('p.soft', need ? 'Only one independent report was found. Two people can share a need, one cannot show it.' : 'Choose two or three reports from different people.'),
      need && h('div.row-btns', go('Try other words', `/discover?topic=${encodeURIComponent(topic.topic)}`, { kind: 'main' })),
      !need && h('ol.slots', [0, 1, 2].map(index => h('li', { class: chosen[index] ? 'is-full' : index === 2 ? 'is-extra' : '' }, chosen[index] ? [h('span.clip', chosen[index].title), button('', () => { picked.delete(chosen[index].id); draw() }, { kind: 'slim icon', glyph: 'close', name: `Remove ${chosen[index].title}` })] : index === 0 ? 'First report' : index === 1 ? 'A second, independent report' : 'A third, if it helps'))),
      limit && say('Three reports at most. Remove one to choose another.', { glyph: 'info' }),
      moved && say('The search changed, so your choice was cleared. Choose again from the new reports.', { kind: 'alert' }),
      known.length > 0 && say(`You already have ${known.length > 1 ? `${known.length} results` : 'a result'} for exactly these reports. Another question gets its own result.`, { actions: go(known.length > 1 ? 'Open the newest' : 'Open that result', `${path(topic.topic)}/${known[0].reference}`) }),
      !need && h('div.row-btns', button('Continue', share, { kind: 'main', 'aria-disabled': String(chosen.length < 2), keep: 'continue', ...(chosen.length < 2 && { onclick: () => { hinted = true; notice(chosen.length ? 'One report is not enough. Choose a second, independent one.' : 'Choose two or three reports first.', { glyph: 'info' }) } }) }), h('span.small.faint', 'You see the exact text first.')))
  }
  const earlier = () => topic.analyses.length > 0 && h('div.led', h('h2', 'Where earlier choices led'), h('ul', topic.analyses.map(one => { const made = store.library.ideas.find(raw => raw.id === one.idea_id); return h('li', h('a.sign', { href: made ? `/ideas/${made.id}` : `${path(topic.topic)}/${one.reference}`, class: made ? 'is-on' : one.reply.kind === 'candidate' && !one.assessment ? 'is-open' : 'is-off', 'data-keep': one.reference }, one.reply.title ?? 'No idea'), h('p.small.faint', made ? 'Your idea' : one.reply.kind !== 'candidate' ? 'The agent found too little evidence' : one.assessment ? (one.assessment.kind === 'solved' ? 'You found it already solved' : 'You found too little evidence') : 'Candidate, waiting for your check', ', ', time(one.received, at)), one.reviewed.question && h('p.small.faint.clip', `You asked: ${one.reviewed.question}`)) })))
  const main = () => {
    const now = current(), older = topic.partial && topic.complete, ended = topic.stopped ? 'stopped' : topic.interrupted ? 'interrupted' : topic.unsaved ? 'unsaved' : null, some = kept().length > 0, had = words(kept())
    const more = h('div.row-btns', button('Search again', () => search(false), { glyph: 'again' }), go('Set a schedule', `/schedule/discover/${encodeURIComponent(topic.topic)}?set=1`, { glyph: 'clock', kind: 'quiet' }), button('Remove topic', () => removal('topic', topic.topic, topic.topic, () => ctx.go('/discover')), { kind: 'quiet', glyph: 'trash' }))
    const head = h('div.topic-head', back('Discover', '/discover'), badge({}, true), h('h1', { tabindex: -1 }, topic.topic), more)
    const failed = SOURCES.filter(([key]) => now[key]?.error), both = failed.length === 2, limited = failed.some(([key]) => WHY[now[key].error]?.startsWith('refused'))
    if (!topic.complete && ended && !early) return h('div.plain', head, h('div.empty',
      h('p.sign.is-off', { stopped: 'You stopped this search', interrupted: 'NeedHound restarted during this search', unsaved: 'This search was not saved' }[ended]),
      h('p.lead', ended === 'unsaved' ? topic.unsaved : !some ? 'Nothing was collected.' : ended === 'stopped' ? `${had} had finished, and its reports are kept. Search again to add ${words(missing())}.` : `${had} finished and is kept. Approve the search again to go on from there.`),
      h('div.row-btns', button('Review the search', resume, { kind: 'main' }), topic.partial?.leads.length > 0 && button(`Show ${count(topic.partial.leads.length, 'report')} from ${had}`, () => show('partial'), { kind: 'quiet' }))))
    const complete = () => older && button(`Show the complete search from ${at(topic.complete.github.checked)}`, () => show('complete'), { kind: 'quiet' })
    const swap = () => view === 'partial' ? complete() : topic.partial?.leads.length > 0 && button('Show the newer reports', () => show('partial'), { kind: 'quiet' })
    const notes = [
      ended === 'interrupted' && say(`NeedHound restarted during a newer search. ${some ? `${had} had finished and is kept. Approve it again to go on from there.` : 'No source had finished.'}`, { kind: 'alert', actions: [button(some ? 'Continue the search' : 'Review the search', resume), swap()] }),
      ended === 'stopped' && say(some ? `You stopped a newer search. ${had} had finished and is kept.` : 'You stopped a newer search before a source finished.', { actions: [button(some ? 'Continue the search' : 'Review the search', resume), swap()] }),
      ended === 'unsaved' && say(topic.unsaved, { kind: 'alert', title: 'A newer search was not saved', actions: [button('Review the search', resume), swap()] }),
      !ended && failed.length > 0 && say(`${both ? 'Neither source answered, so there is nothing new to show.' : `${failed[0][1]} failed, so this search is not complete.${now.leads.length ? ' The reports below come from the other source.' : ''}`}${limited ? ' Wait a few minutes before you try again.' : ''}`, { kind: 'alert', actions: [button(both ? 'Try both again' : `Try ${failed[0][1]} again`, () => search(true)), complete()] }),
      !ended && older && view === 'complete' && say(`This is the last complete search. A newer one from ${at((topic.partial.ask ?? topic.partial.github).checked)} is not complete.`, { actions: button('Show the newer search', () => show('partial')) })].filter(Boolean)
    if (!now.leads.length) {
      const checked = !failed.length && now.github && now.ask
      return h('div.plain', head, coverage(), notes, !both && h('div.empty', h('p.sign.is-off', checked ? 'No matching reports' : 'No matching reports so far'),
        checked ? [h('p.lead', `Checked ${at(now.github.checked)}: the newest GitHub issues for these words, and the first 12 Ask HN posts. This does not mean nobody has the problem. Try fewer or simpler words.`), go('Try another topic', `/discover?topic=${encodeURIComponent(topic.topic)}`, { kind: 'main' })] : h('p.lead', 'The search is not complete, so there may be more.')), topic.analyses.length > 0 && earlier())
    }
    return h('div.map.results', river(), h('div.results-head', head, coverage(), notes), h('div.results-grid', h('section.leads.near', h('h2', count(now.leads.length, 'separate report')), h('ol', { onkeydown: event => { const at = event.target.dataset?.lead; if (at == null) return; const step = { ArrowDown: 1, ArrowUp: -1 }[event.key], next = step && root.querySelector(`[data-lead="${Number(at) + step}"]`); if (next) { event.preventDefault(); focus(next) } } }, now.leads.map(leadRow))), h('div.results-water'), h('div.far.results-far', h('div.results-side', tray(), earlier()))))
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
  put(root, page())
  if (again === 'search') search(false)
  return root
}
