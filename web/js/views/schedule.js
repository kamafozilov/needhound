import { h, put, button, go, back, icon, badge, time, say, seg, notice, redraw, facts, focus } from '../ui.js'
import { prepare, approve, cancel } from '../api.js'
import { need, refresh, store } from '../state.js'
import { gate, crossing, RETURN } from '../gates.js'
import { at, due, next, day, weekday, every, count, number, now } from '../format.js'

export const section = 'schedule'
export const title = data => data.target?.name ?? 'Schedule'
const path = one => `/schedule/${one.kind}/${encodeURIComponent(one.target)}`
const home = one => one.kind === 'project' ? `/projects/${one.target}` : `/discover/${encodeURIComponent(one.target)}`
const from = one => ({ mark: one.kind === 'project' ? one.mark : null, off: one.state === 'disconnected' })

export const load = async ({ params }) => {
  await need('projects', 'schedule')
  if (!params.kind) return {}
  for (let first = true; ; first = false) {
    const target = store.schedule.targets.find(one => one.kind === params.kind && one.target === params.target)
    if (!target) throw Object.assign(new Error(), { status: 404, what: params.kind === 'project' ? 'project' : 'topic' })
    if (!target.schedule.pending) return { target }
    try { return { target, pending: await prepare('/public/schedule/pending', { kind: target.kind, target: target.target, version: target.schedule.version }) } }
    catch (error) { if (!first || !OLD.includes(error.code)) throw error; await refresh('state', 'schedule') }
  }
}
const OLD = ['stale', 'used', 'already_reviewed', 'nothing_new']
export const render = (data, ctx) => data.pending ? pending(data, ctx) : data.target ? set(data.target, ctx) : overview(ctx)

// One switch for every schedule. It is off after each start.
const runner = async (active, after) => { try { await prepare('/public/schedule/runner', { active }); await refresh('state', 'schedule'); after() } catch (error) { notice(`Not changed. ${error.message}`, { kind: 'alert' }) } }

const halted = plan => plan.scope_changed || /^(Paused|Scope changed)/.test(plan.status ?? '')
// Missed times are not repeated, so the next read is the first planned time that is still ahead.
const coming = ({ due, hours }) => due + Math.max(0, Math.ceil((now() - due) / (hours * 3600))) * hours * 3600

const overview = ctx => {
  const root = h('div.plain')
  // The last press counts, also while an earlier one is still on its way.
  let wanted = null, places = null
  const toggle = async event => {
    const first = wanted === null; wanted = event.target.checked
    if (!first) return
    try { for (let sent = null; sent !== wanted;) { sent = wanted; await prepare('/public/schedule/runner', { active: sent }) } }
    catch (error) { notice(`Not changed. ${error.message}`, { kind: 'alert' }) }
    try { await refresh('state', 'schedule') } catch { return } finally { wanted = null; draw() }
  }
  const manual = async one => { try { await approve('/public/schedule/stop', { kind: one.kind, target: one.target, version: one.schedule.version }); await refresh('state', 'schedule'); draw(); notice(`The schedule for ${one.name} is off.`) } catch (error) { await refresh('schedule'); draw(); notice(error.code === 'stale' ? 'This schedule changed in another window. Look at it again.' : error.message, { kind: 'alert' }) } }
  const status = one => {
    const { schedule: plan } = one
    if (plan.running) return ['Reading now', null, 'busy']
    if (plan.pending) return ['Ready to review', null, 'ready']
    if (halted(plan)) return ['Paused', plan.updated, 'paused', plan.status?.match(/^Paused\. ([^.]+)/)?.[1] ?? 'What it may read has changed']
    if (one.state === 'disconnected') return ['Disconnected', null, 'off']
    if (!one.eligible && plan.mode !== 'review_first') return [one.kind === 'project' ? 'Read it once first' : 'Finish one search first', null, 'off']
    return [{ 'No new observations': 'Nothing new', 'No new evidence': 'Nothing new', 'No matches': 'No matching reports', 'Opened for review': 'You reviewed it', Discarded: 'You discarded it', 'Finish the manual search first': 'Skipped, your last search is not complete', 'Missed interval': 'Missed, not repeated', 'Skipped busy target': 'Skipped, it was busy', Stopped: 'You turned it off', Unfinished: 'Did not finish' }[plan.status] ?? plan.status ?? (plan.mode === 'review_first' ? 'Not run yet' : 'No schedule'), plan.updated, '']
  }
  // The path ahead: one stone for each planned read in the next seven days.
  const ahead = (one, active, words) => { const { schedule: plan } = one, on = plan.mode === 'review_first'
    if (halted(plan)) return h('div.ahead', { role: 'img', 'aria-label': 'No read is planned' })
    if (!on) return h('div.ahead.is-manual', h('span', 'Only when you ask'))
    const stops = []; for (let t = coming(plan); t < now() + 604800 && stops.length < 28; t += plan.hours * 3600) stops.push((t - now()) / 604800)
    const node = h('div.ahead', { class: [active ? 'is-running' : 'is-waiting', plan.pending && 'is-blocked'].filter(Boolean).join(' '), role: 'img', 'aria-label': words }, stops.map(share => { const stone = h('i'); stone.style.left = `${Math.max(1, Math.min(share, .992) * 100)}%`; return stone }))
    return node }
  const row = (one, active) => {
    const { schedule: plan } = one, on = plan.mode === 'review_first', [text, updated, kind, why] = status(one)
    const again = one.kind === 'project' ? `/projects/${one.target}?next=read` : `${home(one)}?next=search`, setUp = () => go('Set up', `${path(one)}?set=1`, { kind: 'slim', keep: `set-${one.target}` })
    const when = kind === 'paused' || plan.pending ? 'after you review it' : active && on ? next(coming(plan)) : 'when schedules run'
    const action = plan.pending ? go('Review', path(one), { kind: 'main slim' }) : kind === 'paused' ? one.eligible ? setUp() : go(one.kind === 'project' ? 'Read again' : 'Search again', again, { kind: 'slim', keep: `fix-${one.target}` }) : on ? go('Change', `${path(one)}?set=1`, { kind: 'slim', keep: `edit-${one.target}` }) : one.eligible ? setUp() : go(one.kind === 'project' ? 'Read once' : 'Search', one.state === 'disconnected' ? home(one) : again, { kind: 'slim', keep: `set-${one.target}` })
    return h('li.plan', { class: kind && `is-${kind}` }, h('div.plan-name', badge(from(one)), h('div', h('a.strong.plan-link', { href: home(one), 'data-keep': home(one) }, one.name), on ? h('p.small.faint', every(plan.hours), ', next ', active && !plan.pending && kind !== 'paused' ? time(coming(plan), next) : when) : kind === 'paused' && h('p.small.faint', 'Off until you set it up again'))),
      ahead(one, active, `${every(plan.hours)}, next ${when}`), h('div.plan-last', h('p', { class: kind === 'ready' || kind === 'paused' ? 'strong' : '' }, kind === 'busy' ? h('span.busy', text) : text), why && h('p.small', why), updated && h('p.small.faint', time(updated))),
      h('div.plan-act', action, on && button('Turn off', () => manual(one), { kind: 'slim quiet', name: `Turn off the schedule for ${one.name}`, title: null, keep: `manual-${one.target}` })))
  }
  const draw = () => {
    const { runner: state, targets } = store.schedule, on = targets.filter(one => one.schedule.mode === 'review_first')
    // A row stays where it was when the page opened, so a press never lands on another row.
    const rank = ({ schedule: plan }) => plan.pending ? 0 : plan.mode === 'review_first' || halted(plan) ? 1 : 2, place = one => { const index = places.indexOf(path(one)); return index < 0 ? places.length : index }
    places ??= targets.toSorted((one, two) => rank(one) - rank(two)).map(path)
    const order = targets.toSorted((one, two) => place(one) - place(two))
    const box = h('input.switch', { type: 'checkbox', role: 'switch', checked: wanted ?? state.active, id: 'runner', 'data-keep': 'runner', onchange: toggle })
    const text = state.failure ? ['Schedules stopped', state.failure] : state.active ? on.length ? ['Schedules are running', 'Closing this tab changes nothing. The computer must be awake and NeedHound must be running.'] : ['Schedules are on, but none is set', 'Set up a schedule below. Nothing is read until then.'] : on.length ? ['Schedules are off', `${count(on.length, 'schedule is', 'schedules are')} set, but nothing will run until you turn this on. It is off each time NeedHound starts.`] : ['Schedules are off', 'No project or topic has a schedule. NeedHound reads only when you ask.']
    redraw(root, h('div.head', h('h1', { tabindex: -1 }, 'Schedule')),
      h('div.runner', { class: state.failure ? 'is-bad' : state.active && on.length ? 'is-on' : '' }, box, h('label', { for: 'runner' }, h('span.strong', text[0]), h('span.soft', text[1]))),
      targets.length ? [h('div.plan.plan-head', { 'aria-hidden': 'true' }, h('span', 'Project or topic'), h('div.axis', on.length > 0 && Array.from({ length: 8 }, (_, index) => h('span', index === 0 ? 'Now' : index === 7 ? '' : weekday(now() + index * 86400)))), h('span', 'Last scheduled read'), h('span')), h('ul.plans', order.map(one => row(one, state.active)))] : h('div.empty', h('p.sign.is-off', 'Nothing to schedule yet'), h('p.lead', 'Link a project or search a topic first. Then NeedHound can look again at set times and keep the result for you to review.'), h('div.row-btns', go('Add a project', '/add', { kind: 'main' }), go('Search public reports', '/discover'))),
      targets.length > 0 && h('p.small.faint.plan-note', 'A scheduled read never shares anything with an agent. Missed times are not repeated.'))
  }
  ctx.changed = async () => { await refresh('schedule'); draw() }
  draw()
  return root
}

const placeOf = consent => {
  const source = consent.project?.scope.source
  if (!source) return [['Topic', consent.scope.name], ['GitHub query', h('span.mono', consent.scope.query)], ['Ask HN', 'The first 12 public posts. It never receives the topic.'], ['Your IP address', 'Both services see it']]
  if (source.kind === 'folder') return [['Folder', h('span.mono', source.root)], ['Files', h('span.mono', consent.project.scope.files.join(', '))], ['Ignore rules', h('span.mono', source.rules.map(rule => rule.name).join(', ') || 'None')], ['Contents', 'Your current files, with edits that are not in Git yet'], ['Network', 'None. No service is contacted']]
  return [['Repository', h('span.mono', source.repository)], ['ID and branch', h('span.mono', `${source.repository_id}, ${source.branch}`)], ['Files', h('span.mono', consent.project.scope.files.join(', '))], ['GitHub', 'It sees your IP address and the repository name']]
}
const set = (target, ctx) => {
  const root = h('div.fill'), plan = target.schedule, replacing = plan.mode === 'review_first'
  let hours = plan.hours ?? 24, offer = null, trouble = null, done = false, turn = 0
  const ready = target.eligible
  // The button sends exactly the review on the screen. A new choice takes the old review away until its own is ready.
  const ask = async () => { const mine = ++turn; offer = null; try { const next = await prepare('/public/schedule/review', { kind: target.kind, target: target.target, version: plan.version, hours }); if (mine !== turn) return; offer = next; if (offer.consent.scope) offer.consent.scope.name = target.name; trouble = null } catch (error) { if (mine !== turn) return; trouble = error.code === 'stale' ? 'This schedule changed in another window. Nothing was turned on.' : error.message } draw() }
  const turnOn = async () => {
    try { await approve('/public/schedule/review', { kind: target.kind, target: target.target, nonce: offer.nonce }); await refresh('state', 'schedule'); done = true; draw(); focus(root.querySelector('h1')) }
    catch (error) { trouble = error.code === 'expired' || error.code === 'used' ? 'This review expired. Nothing was turned on.' : error.code === 'stale' ? 'The files, rules or schedule changed. Nothing was turned on.' : `Nothing was turned on. ${error.message}`; offer = null; await refresh('schedule'); Object.assign(plan, store.schedule.targets.find(one => one.target === target.target)?.schedule); draw(); focus(root.querySelector('.say.is-alert')) }
  }
  const draw = () => {
    const { active } = store.schedule.runner
    if (!ready) return put(root, crossing([back('Schedule', '/schedule'), h('h1', { tabindex: -1 }, target.kind === 'project' ? `Read ${target.name} once first` : 'Finish one search first'), h('p.lead', target.kind === 'project' ? 'A schedule repeats a read that you approved since NeedHound started. There is no such read for this project yet.' : 'A schedule repeats a complete search. This topic has none yet.'), h('div.row-btns', go(target.kind === 'project' ? 'Read it now' : 'Review the search', target.kind === 'project' ? `/projects/${target.target}?next=read` : `${home(target)}?next=search`, { kind: 'main' }))], [gate('later', target.kind === 'project' ? 'Read once' : 'Search once'), gate('later', 'Repeat it on a schedule'), gate('later', 'Turn schedules on')]))
    const scope = offer ? facts(placeOf(offer.consent)) : trouble ? h('p.soft', 'Prepare the review again to see the exact scope.') : h('p.busy', 'Preparing')
    if (done) return redraw(root, crossing([back('Schedule', '/schedule'), h('div.side-head', h('h1', { tabindex: -1 }, 'The schedule is set'), h('p.lead', `${every(hours)} for ${target.name}. Results wait for your review.`)), h('div.panel', scope), h('div.row-btns', go('See all schedules', '/schedule', { kind: active ? 'main' : '' }))],
      [gate('open', every(hours), h('p.soft', active ? ['First read ', time(offer.consent.first, due)] : 'It starts when schedules are on.')), active ? gate('open', 'Schedules are running', h('p.soft', 'Closing this tab changes nothing.')) : gate('now', 'Turn schedules on', [h('p', 'This is one switch for every schedule you set. It is off each time NeedHound starts.'), h('div.row-btns', button('Turn schedules on', () => runner(true, draw), { kind: 'main' }))]), gate('later', 'Share with an agent', h('p', 'Always asked again, for each result.'))]))
    redraw(root, crossing([back('Schedule', '/schedule'), h('div.side-head', h('h1', { tabindex: -1 }, replacing ? `Change the schedule for ${target.name}` : `Look again at ${target.name}`), h('p.lead', replacing ? 'This replaces the schedule you have now.' : 'NeedHound repeats the same read and keeps the result for you.')),
      trouble && say(trouble, { kind: 'alert', actions: button('Prepare it again', ask) }), h('div.panel', h('h2', { class: 'panel-title' }, 'What each read covers'), scope)],
    [gate('open', target.kind === 'project' ? 'You allowed a read like this' : 'You approved a search like this', h('p.soft', replacing ? `Now: ${every(plan.hours).toLowerCase()}.` : 'In this session.')),
      gate('now', 'Repeat it on a schedule', [seg('How often', [[6, 'Every 6 hours'], [24, 'Every 24 hours'], [168, 'Every 7 days']], hours, value => { hours = value; ask(); draw() }), h('p', 'First read: ', offer ? [h('span.strong', time(offer.consent.first, due)), active ? '.' : ', if schedules are on by then.'] : trouble ? 'not ready.' : 'preparing.'), h('p', 'Nothing is shared with an agent. Missed times are not repeated.'), h('div.row-btns', button(replacing ? 'Replace the schedule' : 'Set the schedule', turnOn, { kind: 'main', disabled: !offer, keep: 'turn-on' }), button('Cancel', () => { if (offer) cancel('/public/schedule/review', { kind: target.kind, target: target.target, nonce: offer.nonce }).catch(() => {}); ctx.go('/schedule') }, { kind: 'quiet' }))]),
      gate(active ? 'open' : 'later', active ? 'Schedules are running' : 'Turn schedules on', h('p', active ? 'One switch for every schedule.' : 'A separate step, after this one.')), gate('later', 'Share with an agent', h('p', 'Always asked again, for each result.'))]))
  }
  draw(); if (ready) ask()
  return root
}

// What a schedule found. It waits here until the user keeps or discards it.
const pending = ({ target, pending: offer }, ctx) => {
  const root = h('div.fill'), project = target.kind === 'project', { view } = offer; let trouble = null, ended = null
  const off = target.schedule.mode !== 'review_first'
  const settle = async keep => {
    try {
      const answer = await approve('/public/schedule/pending', { kind: target.kind, target: target.target, nonce: offer.nonce, keep }); await refresh('state', 'schedule', 'projects')
      if (!keep) { ended = 'discarded'; draw(); return focus(root.querySelector('h1')) }
      if (project) return ctx.go(`/projects/${target.target}?next=read`)
      ctx.go(home(target)); notice('The new reports are in this topic now.')
    } catch (error) { trouble = error.code === 'expired' ? 'This review expired. The result is still waiting.' : OLD.includes(error.code) ? 'This result changed in another window. Nothing was kept or discarded.' : `Nothing was changed. ${error.message}`; draw(); focus(root.querySelector('.say.is-alert')) }
  }
  const look = async () => { await refresh('state', 'schedule'); store.schedule.targets.find(one => one.target === target.target)?.schedule.pending ? ctx.reload() : ctx.go('/schedule') }
  const reports = project ? [] : view.leads.flat(), fresh = reports.filter(one => view.new?.includes(one.id) ?? true), before = reports.length - fresh.length
  const draw = () => put(root, ended ? h('div.plain', back('Schedule', '/schedule'), h('div.empty', h('p.sign.is-off', 'Discarded'), h('h1', { tabindex: -1 }, project ? 'The scheduled read was discarded' : 'The new reports were discarded'), h('p.lead', project ? 'Your files were not changed.' : 'The same reports will not come back.', off ? '' : ' The schedule goes on.'), go('Back to Schedule', '/schedule', { kind: 'main' })))
    : crossing([back('Schedule', '/schedule'), h('div.side-head', h('h1', { tabindex: -1 }, project ? `${target.name} has new text to review` : `New reports for “${target.name}”`), h('p.lead', 'Found by your schedule ', time(offer.updated, at), '.')), off && say('This schedule is off now. The result it left still waits for you.'),
      trouble && say(trouble, { kind: 'alert', actions: button('Look again', look) }),
      project ? h('div.panel.stack-5', offer.changed != null ? h('p.big', h('b.nums', number(offer.changed)), ` ${offer.changed === 1 ? 'item is' : 'items are'} new or changed`) : h('p.soft', 'You last read this project with an earlier version of NeedHound, so the changed items cannot be counted. It stored these facts, not the text:'), offer.changed == null && view.facts.length > 0 && h('ul.dots', view.facts.map(fact => h('li', fact))), facts([view.root ? ['Folder', h('span.mono', view.root)] : ['Repository', h('span.mono', view.repository)], view.commit && ['Commit', h('span.mono', view.commit.slice(0, 7))], ['Files', h('span.mono', view.files.join(', '))]]))
        : h('div.sheet', { tabindex: 0, role: 'group', 'aria-label': 'New reports' }, h('ul.ticks', fresh.map(one => h('li', h('div.tick.is-fixed', icon('topic', 20), h('span.strong', one.title), h('span.aside', time(one.published, day)), h('span.more-text', one.excerpt)))))), !project && h('div.sheet-foot', h('p', `GitHub ${count(view.github.count, 'issue')}, Ask HN ${count(view.ask.count, 'post')}`, before > 0 && `. You have ${number(before)} of them already`))],
    [gate('open', 'You allowed this schedule', h('p.soft', off ? 'It is off now.' : `${every(target.schedule.hours)}.`)),
      gate('now', project ? 'Read the same files again' : 'Keep these reports', [h('p', project ? 'NeedHound stored only that something changed, never the text. To use it, allow one new read of the same files.' : 'They join the topic in Discover. Nothing is shared.'), h('div.row-btns', button(project ? 'Read and review' : 'Keep in Discover', () => settle(true), { kind: 'main', keep: 'keep' }), button('Discard', () => settle(false)), button('Later', () => { cancel('/public/schedule/pending', { kind: target.kind, target: target.target, nonce: offer.nonce }).catch(() => {}); ctx.go('/schedule') }, { kind: 'quiet' }))]),
      gate('later', 'Choose what to share'), RETURN()]))
  draw()
  return root
}
