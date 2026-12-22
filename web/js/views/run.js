import { h, put, button, go, act, link, back, icon, badge, time, say, seg, field, notice, copy, command, facts, redraw, focus, announce } from '../ui.js'
import { api, get, prepare, approve, cancel } from '../api.js'
import { need, refresh, store, changes } from '../state.js'
import { idea } from '../model.js'
import { gate, crossing, AGENTS, RETURN, reader } from '../gates.js'
import { draft } from '../draft.js'
import { ideaRows } from '../rows.js'
import { river } from './home.js'
import { bytes, size, weight, count, at, left, now, list, sentence } from '../format.js'

const LIMIT = 16384, QUESTION = 1000, SETTLE = 700, NAMES = ['package.json', 'Cargo.toml', 'pyproject.toml']
export const section = data => ({ discover: 'discover', topic: 'discover', idea: 'home' })[data?.run?.target.kind ?? data?.kind] ?? 'projects'
export const title = data => data.run ? `Run for ${data.run.target.name}` : 'Share with your agent'
const projectOf = id => store.projects.find(one => one.id === id)
const PLAN = { claude: ['Claude Code uses your own plan. NeedHound cannot see your limits or charges.', 'Type /usage in Claude Code to check.'], codex: ['Codex uses your own plan. NeedHound cannot see your limits or charges.', 'Type /status in Codex to check.'], other: ['Your agent may use a paid plan. NeedHound cannot see its limits or charges.', 'Check them in that agent.'] }

// An agent that was checked is ready if its settings name this NeedHound and do not turn it off. Without a check, it is ready
// if it was here before.
const ready = agent => agent?.added == null ? Boolean(agent?.seen) : agent.added && !agent.off && agent.command_matches !== false

export const load = async ({ params, query }) => {
  await need('library', 'projects')
  if (params.id) return { run: await get(`/runs/${params.id}`) }
  const id = query.get('project'), topic = query.get('topic'), one = query.get('idea')
  const agents = await get('/agents')
  if (id) {
    const project = projectOf(id); if (!project) throw Object.assign(new Error(), { status: 404, what: 'project' })
    const read = draft.reads.get(id)
    return { kind: 'project', project, read: read && read.expires > now() ? read : null, agents }
  }
  if (topic) return { kind: 'discover', topic, picked: draft.topic?.topic === topic ? draft.topic : null, agents }
  const raw = store.library.ideas.find(item => item.id === one); if (!raw) throw Object.assign(new Error(), { status: 404, what: 'idea' })
  return { kind: 'idea', item: idea(raw, store.library.projects), agents }
}
export const render = (data, ctx) => data.run ? open(data.run, ctx) : fresh(data, ctx)

// 1. Choose, then 2. review the exact text and share it.
const fresh = (data, ctx) => {
  const root = h('div.fill'), { kind, project, read, picked, item } = data
  const home = kind === 'project' ? [project.name, `/projects/${project.id}`] : kind === 'discover' ? [data.topic, `/discover/${encodeURIComponent(data.topic)}`] : [item.title, `/ideas/${item.id}`]
  const memory = kind === 'project' ? read : kind === 'discover' ? picked : draft.ideas.get(item.id) ?? draft.ideas.set(item.id, {}).get(item.id)
  if (!memory) return root.append(crossing([back(home[0], home[1]), h('h1', kind === 'project' ? 'Read the files again first' : 'Choose reports first'), h('p.lead', kind === 'project' ? 'NeedHound keeps the text of your files in memory for 30 minutes and never writes it down. That time is over, or NeedHound restarted.' : 'Your choice of reports was kept in memory only, and it is gone.'), h('div.row-btns', kind === 'project' ? go('Read again', `/projects/${project.id}?next=read`, { kind: 'main' }) : go('Choose reports', home[1], { kind: 'main' }))],
    [kind === 'project' ? gate('later', 'Read your files once', h('p', 'You approve the exact files again.')) : gate('later', 'Choose two or three reports'), gate('later', 'Share the text you choose', h('p', 'Nothing was shared.')), RETURN()])), root
  memory.chosen ??= new Set(kind === 'project' ? read.items.filter(one => one.state === 'shared').map(one => one.id) : [])
  memory.question ??= ''
  memory.agent ??= data.agents.find(one => ready(one) && one.signed_in !== false)?.agent ?? 'claude'
  let offer = null, allow = false, trouble = null, shown = null, since = -Infinity
  // The same record that goes into the text.
  const record = () => { const { raw } = item; return { idea_id: item.id, revision: item.revision, decision: item.history[0]?.state ?? 'active', decision_version: item.version, recorded_at: raw.recorded_at, ...(raw.analysis ? { discover: raw.analysis.reply } : { project_id: raw.project_id, recommendation: raw.recommendation }) } }

  const chosen = () => kind === 'project' ? read.items.filter(one => memory.chosen.has(one.id)) : kind === 'discover' ? picked.reports : [item]
  const used = () => chosen().reduce((sum, one) => sum + weight(one.excerpt ?? one.text ?? JSON.stringify(record(), null, 2)), 0) + weight(memory.question)
  const from = kind === 'project' ? gate('open', 'You allowed one read', h('p.soft', `${list(read.files)}, ${at(read.at)}. ${count(read.items.length, 'item')} found.`)) : kind === 'discover' ? gate('open', 'You searched public reports', h('p.soft', `You chose ${count(picked.reports.length, 'report')}.`)) : gate('open', 'This idea is in your library', h('p.soft', `Revision ${item.revision}.`))

  const choose = () => {
    const question = h('textarea.input', { rows: 3, maxlength: 1000, 'data-keep': 'question', placeholder: kind === 'project' ? 'For example: Why does our CI cache miss?' : 'For example: Is there a tool that already does this?', oninput: event => { memory.question = event.target.value; totals() } })
    question.value = memory.question
    const before = kind === 'project' && read.items.some(one => one.state === 'shared'), lead = h('span')
    const total = h('p', { role: 'status' }), next = button('Review the exact text', review, { kind: 'main', keep: 'review' }), hint = h('div')
    const totals = () => {
      const picks = chosen(), sum = used(), weak = kind === 'project' && picks.length > 0 && picks.every(one => NAMES.includes(one.file))
      lead.textContent = before ? 'Items you shared before start selected. Only selected items go into the text.' : picks.length ? 'Only what you selected goes into the text.' : 'Nothing is selected yet. Only what you select goes into the text.'
      total.textContent = `${kind === 'project' ? `${picks.length} of ${read.items.length} items selected. ` : ''}${size(sum)} of 16 KB used.`
      const stop = !picks.length ? 'Select at least one item.' : sum > LIMIT ? 'This is more than 16 KB. Clear an item or shorten the question.' : weight(memory.question.trim()) > QUESTION ? `Your question has ${bytes(weight(memory.question.trim()))}. Shorten it to 1,000.` : null
      next.setAttribute('aria-disabled', String(Boolean(stop))); next.stop = stop
      put(hint, stop && picks.length ? say(stop, { kind: 'alert' }) : weak ? say('You selected only names and counts. They rarely show a problem, so ideas will be weak. Add a passage from the README.') : null)
    }
    const files = kind === 'project' ? [...new Set(read.items.map(one => one.file))] : []
    const usable = one => one.state === 'new' || one.state === 'shared'
    const tick = one => { const off = !usable(one); return h('li', h('label.tick', { class: off && 'is-off' }, h('input.box', { type: 'checkbox', checked: memory.chosen.has(one.id), disabled: off, 'data-keep': one.id, onchange: event => { event.target.checked ? memory.chosen.add(one.id) : memory.chosen.delete(one.id); totals(); heads() } }),
      h('span.strong', one.heading), h('span.aside', one.state === 'shared' ? 'Shared before, unchanged' : one.state === 'secret' ? 'Looks like a secret' : one.state === 'unavailable' ? 'Unavailable' : bytes(weight(one.text))),
      h('span.more-text', one.state === 'secret' ? 'This may hold a password or key, so it cannot be selected. NeedHound does not catch every secret. Check the rest yourself.' : one.state === 'unavailable' ? 'It has hidden characters, so it cannot be shared.' : one.text))) }
    const buttons = files.map(name => button('', () => { const mine = read.items.filter(one => one.file === name && usable(one)), all = mine.every(one => memory.chosen.has(one.id)); mine.forEach(one => all ? memory.chosen.delete(one.id) : memory.chosen.add(one.id)); draw() }, { kind: 'slim quiet', keep: `all-${name}` }))
    const heads = () => files.forEach((name, index) => { const mine = read.items.filter(one => one.file === name && usable(one)), all = mine.length && mine.every(one => memory.chosen.has(one.id)); buttons[index].textContent = all ? 'Clear' : 'Select all'; buttons[index].setAttribute('aria-label', `${all ? 'Clear' : 'Select all'} in ${name}`) })
    const sheet = kind === 'project' ? h('div.sheet', { tabindex: 0, role: 'group', 'aria-label': 'Items found in your files' }, files.map((name, index) => [h('div.group', icon('file', 18), h('span.mono', name), h('span.push', buttons[index])), h('ul.ticks', read.items.filter(one => one.file === name).map(tick))]))
      : kind === 'discover' ? h('div.sheet', { tabindex: 0, role: 'group', 'aria-label': 'Chosen reports' }, h('ul.ticks', picked.reports.map(one => h('li', h('div.tick', { class: 'is-fixed' }, icon('check', 20), h('span.strong', one.title), h('span.aside', time(one.published, value => at(value).split(',')[0])), h('span.more-text', one.excerpt))))))
      : h('pre.sheet', { tabindex: 0, 'aria-label': 'The idea record' }, JSON.stringify(record(), null, 2))
    heads(); totals()
    return crossing([back(home[0], home[1]),
      h('div.side-head', h('h1', { tabindex: -1 }, { idea: 'Ask an agent to check this idea', discover: 'Ask an agent about these reports' }[kind] ?? 'Choose what your agent may read'), h('p.lead', kind === 'project' ? lead : kind === 'discover' ? 'They go into the text with their titles and dates.' : 'The whole record of this idea goes into the text. There is nothing to select.')),
      sheet, h('div.sheet-foot', total, kind === 'discover' && link('Change the reports', home[1]))],
    [from, gate('now', kind === 'project' ? 'Choose the text' : 'Add a question', [field('Your question (optional)', question, 'Your own words, up to 1,000 bytes. The agent reads them with the text.'), hint, trouble && say(trouble, { kind: 'alert' }), h('div.row-btns', next, kind === 'project' && button('Clear all', () => { memory.chosen.clear(); draw() }, { kind: 'quiet' }))]),
      gate('later', 'Share it once', h('p', 'You see the exact text first.')), RETURN()])
  }
  const target = () => kind === 'project' ? { kind, read: read.read, items: chosen().map(one => one.id) } : kind === 'discover' ? { kind, topic: picked.topic, revision: picked.revision, ids: picked.reports.map(one => one.id) } : { kind, idea_id: item.id, revision: item.revision, project_id: item.raw.project_id ?? null, decision_version: item.version }
  const review = async event => {
    const stop = event?.currentTarget?.stop; if (stop) { notice(stop, { glyph: 'info' }); return }
    trouble = null
    try { offer = await prepare('/runs', { target: target(), question: memory.question.trim() }); offer.until = now() + 300; allow = false; draw(true) }
    catch (error) {
      if (error.code === 'expired' && kind === 'project') { draft.reads.delete(project.id); return ctx.reload() }
      if (error.code === 'sharing_blocked') { offer = { blocked: true, text: '', bytes: used() }; return draw(true) }
      if (error.code === 'stale' && kind === 'idea') { await ctx.reload(); return notice('This idea or your decision about it changed. This is its record now.', { kind: 'alert' }) }
      offer = null; trouble = error.code === 'stale' ? 'The search changed since you chose these reports. Go back and choose again.' : error.message; draw(); focus(root.querySelector('.say.is-alert'))
    }
  }
  const sheetOf = () => h('pre.sheet', { tabindex: 0, 'aria-label': 'Exact text to share' }, offer.text)
  const share = () => {
    const agent = data.agents.find(one => one.agent === memory.agent), name = AGENTS[memory.agent], known = memory.agent === 'other' || ready(agent), busy = store.state.run
    const opens = memory.agent === 'claude' ? 'open Claude Code' : memory.agent === 'codex' ? 'copy the command' : 'copy the prompt'
    const choice = seg('Agent', [['claude', 'Claude Code'], ['codex', 'Codex'], ['other', 'Other']], memory.agent, value => { memory.agent = value; draw() })
    const result = h('input.switch', { type: 'checkbox', role: 'switch', checked: allow, 'data-keep': 'allow', onchange: event => { allow = event.target.checked; draw() } })
    draft.back = { name: home[0], agent: memory.agent, href: `/runs/new?${kind === 'project' ? 'project' : kind === 'discover' ? 'topic' : 'idea'}=${encodeURIComponent(kind === 'project' ? project.id : kind === 'discover' ? data.topic : item.id)}&step=text` }
    let ask; shown = around()
    if (offer.blocked || store.state.settings.sharing_blocked) ask = [gate('now', 'Sharing is blocked', [h('p', 'You blocked sharing in Settings. Nothing leaves NeedHound until you allow it again.'), h('div.row-btns', go('Open sharing settings', '/settings/sharing', { kind: 'main' }))]), RETURN()]
    else if (busy) ask = [gate('now', 'Another run is open', [h('p', `${AGENTS[busy.agent]} still has access to the text for ${busy.target.name}. Only one run can be open.`), h('div.row-btns', go('Open that run', `/runs/${busy.id}`, { kind: 'main' }), button('Stop that run', async () => { try { await approve(`/runs/${busy.id}/stop`) } catch (error) { if (error.code !== 'stale') notice(error.message, { kind: 'alert' }) } await refresh('state'); draw() }))]), RETURN()]
    else if (!known) ask = [gate('now', `Connect ${name} first`, [choice, h('p', `${name} does not know NeedHound yet. Your text stays here while you connect it.`), h('div.row-btns', go(`Connect ${name}`, '/settings/agents?back=text', { kind: 'main' }))]), RETURN()]
    else ask = [
      gate('now', `Share this text once with ${name === 'Your agent' ? 'your agent' : name}`, [choice, h('p', PLAN[memory.agent][0], ' ', PLAN[memory.agent][1], ' If you have extra credits, a run may use them.'), h('p', memory.agent === 'other' ? 'Your agent' : name, ' may send the text to its provider. It also keeps its own tools, and NeedHound cannot limit them.'), memory.agent === 'other' && h('p', 'It needs the NeedHound tools. ', link('See how to connect it', '/settings/agents?back=text'))]),
      gate(allow ? 'open' : 'later', 'Allow one result back', [h('label.pick', result, h('span', h('span.strong', 'Allow one result'), h('br'), h('span.soft', allow ? 'It can save one result here. It cannot decide for you.' : `Off. No idea can come back to NeedHound. You read the answer in ${name === 'Your agent' ? 'your agent' : name} only.`)))], { back: true, word: allow ? 'on' : 'off' }),
      h('div.act', h('div.row-btns', button(allow ? `Share and ${opens}` : 'Share without a result', send, { kind: 'main', keep: 'share', disabled: Boolean(trouble) }), button('Back', () => leave(), { kind: 'quiet', keep: 'back-to-choice' })), h('p.small.faint', `Shares ${bytes(offer.bytes)} and ${opens.replace('open', 'opens').replace('copy', 'copies')}. `, `You have 10 minutes to start the agent, then 15 minutes ${allow ? 'for the result' : 'until its access ends'}.`))]
    return crossing([
      h('div.side-head', h('h1', { tabindex: -1 }, 'Read the exact text'), h('p.lead', !offer.text ? 'Sharing is blocked, so there is no text to read yet.' : kind === 'project' ? `This is everything your agent gets from NeedHound about ${project.name}.` : `This is everything your agent gets from NeedHound about ${kind === 'discover' ? 'this topic' : 'this idea'}.`)),
      trouble && say(trouble.text, { kind: 'alert', actions: button('Prepare it again', review) }),
      offer.previous && !trouble && say(`You already have a result for exactly this text, from ${at(offer.previous.recorded)}. NeedHound keeps it and refuses a different one.`, { actions: [go('Open that result', offer.previous.link), button('Change the text', () => leave(), { kind: 'quiet' })] }),
      offer.text && sheetOf(), offer.text && h('div.sheet-foot', h('p', bytes(offer.bytes)), h('p', 'Nothing is shared yet'))],
    [gate('open', kind === 'project' ? `You chose ${count(chosen().length, 'item')}` : kind === 'discover' ? `You chose ${count(chosen().length, 'report')}` : 'You chose this idea', h('p.soft', act('Change', () => leave()))), ask])
  }
  const leave = () => { const old = offer; offer = trouble = null; draw(true); if (old?.nonce) cancel('/runs', { nonce: old.nonce }).catch(() => {}) }
  const send = async event => {
    if (performance.now() - since < SETTLE) return
    const trigger = event.currentTarget; trigger.disabled = true
    try {
      const run = await approve('/runs', { nonce: offer.nonce, agent: memory.agent, allow_result: allow })
      if (run.start?.link) draft.opening = run.id
      else if (run.start) { const copied = navigator.clipboard?.writeText(run.start.command).then(() => { draft.copied = run.id }).catch(() => {}); await Promise.race([copied, new Promise(done => setTimeout(done, 400))]) }
      await refresh('state'); ctx.go(`/runs/${run.id}`)
    } catch (error) {
      if (error.code === 'expired' || error.code === 'used') trouble = { text: 'This review expired. Nothing was sent.' }
      else if (error.code === 'stale') trouble = { text: 'The files or records behind this text changed. Nothing was sent.' }
      else if (error.code === 'run_open') await refresh('state')
      else trouble = { text: `Nothing was sent. ${error.message}` }
      draw(); if (trouble) focus(root.querySelector('.say.is-alert'))
    }
  }
  const draw = first => {
    if (!first) { const read = root.querySelector('.sheet')?.scrollTop; redraw(root, offer ? share() : choose()); const sheet = root.querySelector('.sheet'); if (sheet && read) sheet.scrollTop = read; return }
    put(root, offer ? share() : choose()); scrollTo(0, 0); root.querySelector('h1').focus({ preventScroll: true })
  }
  put(root, choose())
  if (ctx.query.get('step') === 'text') review()
  // What the choice depends on can change by itself. A click that was already on its way must not share.
  const around = () => JSON.stringify([store.state.run?.id, store.state.settings.sharing_blocked, data.agents.map(ready)])
  ctx.changed = async () => {
    if (!offer) return
    data.agents = await get('/agents').catch(() => data.agents)
    if (!offer) return
    if (offer.blocked && !store.state.settings.sharing_blocked) return review()
    if (around() !== shown) { draw(); since = performance.now() }
  }
  return root
}

// An open or finished run
const open = (first, ctx) => {
  const root = h('div.fill'); let run = first
  const target = () => run.state === 'removed' ? { project: ['Projects', '/projects'], topic: ['Discover', '/discover'] }[run.target.kind] ?? ['Home', '/'] : run.target.kind === 'project' ? [run.target.name, `/projects/${run.target.id}`] : run.target.kind === 'topic' ? [run.target.name, `/discover/${encodeURIComponent(run.target.id)}`] : [run.target.name, `/ideas/${run.target.id}`]
  const name = () => AGENTS[run.agent], inside = () => name() === 'Your agent' ? 'your agent' : name(), who = () => reader(run)
  const named = client => client.version ? `${client.name} ${client.version}` : client.name

  // An answer that is older than the last change of this page is dropped.
  let turn = 0
  const show = (next, moved) => { run = next; draw(moved) }
  const reload = async () => {
    const mine = ++turn, next = await get(`/runs/${run.id}`).catch(() => null)
    if (!next || mine !== turn || (run.ended && JSON.stringify(next) === JSON.stringify(run))) return
    if (next.ended) { await need('library', 'projects').catch(() => {}); if (mine !== turn) return }
    show(next, next.state !== run.state)
  }
  const send = async (method, path, body, gone) => {
    turn++
    // The run is read again after the shared state, because the agent may have moved on since this answer.
    try { let next = await method(`/runs/${run.id}${path}`, body); await refresh('state'); next = await get(`/runs/${run.id}`); turn++; show(next, next.state !== run.state); return true }
    catch (error) { turn++; await reload(); notice(error.code !== 'stale' ? error.message : run.ended ? 'This run already ended.' : gone, { kind: 'alert' }) }
  }
  const change = (body, gone) => send(prepare, '', body, gone)
  const stop = () => send(approve, '/stop', {})
  const judge = async (client, verdict) => { if (settled() && await change({ client: verdict, name: client.name }, `“${client.name}” does not ask any more.`) && verdict === 'refuse') notice(`“${client.name}” cannot read this text.`) }

  const clock = () => h('p.clock', h('strong.nums', { 'data-until': run.expires }, left(run.expires - now())), h('span', run.state === 'waiting' ? 'left to start the agent' : run.allow_result ? 'left for the result' : 'left until its access ends'))
  const shared = () => gate('open', run.read_at ? 'You shared this text' : 'You allowed this text', h('p.soft', `${bytes(run.bytes)}, ${count(run.items.length, run.target.kind === 'topic' ? 'report' : run.target.kind === 'idea' ? 'record' : 'item')}, ${at(run.started)}`))
  const result = () => run.allow_result ? gate('open', 'One result may come back', h('p.soft', 'You allowed it for this run only.'), { back: true })
    : gate(run.state === 'working' ? 'now' : 'later', 'No result may come back', [h('p', `The answer stays in ${run.client ? who() : inside()}.`), h('div.row-btns', button('Allow one result', () => change({ allow_result: true })))], { back: true })

  // The question appears by itself, so a click that was already on its way must not answer it.
  let asked = null, since = 0
  const settled = () => performance.now() - since > SETTLE
  const question = client => say(`A program named “${client.name}”${client.version ? `, version ${client.version},` : ''} asked for this text. ${run.agent === 'other' ? '' : `You chose ${name()}. `}Let it read only if you started it.`,
    { kind: 'alert', title: run.agent === 'other' ? 'A program wants to read this' : 'Another program wants to read this', actions: [button('Let it read', () => judge(client, 'allow')), button('Refuse', () => judge(client, 'refuse'))] })
  const soon = () => run.expires - now() < 120
  let late = false
  const active = () => {
    if (run.asking?.name !== asked) { asked = run.asking?.name; since = performance.now() }
    const live = run.state === 'waiting'; late = soon()
    const lead = live ? { claude: ['Press Enter in Claude Code', 'A terminal should open with the prompt filled in. Nothing happens until you press Enter.'], codex: ['Start Codex', `${draft.copied === run.id ? 'The command is copied.' : 'Copy the command below.'} Paste it into a terminal and press Enter.`], other: ['Start your agent', `${draft.copied === run.id ? 'The prompt is copied. Paste it' : 'Paste this prompt'} into an agent that has the NeedHound tools.`] }[run.agent] : [`${who()} is working`, run.allow_result ? 'The result appears here. You can leave this screen and keep using NeedHound.' : 'It has the text, but it cannot send a result back.']
    return crossing([
      back(target()[0], target()[1]), h('div.side-head', h('h1', { tabindex: -1 }, lead[0]), h('p.lead', lead[1])),
      run.asking && question(run.asking),
      run.refused && say(`NeedHound could not accept it. ${run.refused} The agent can correct it and try again.`, { title: 'A result was refused' }),
      live && late && say('Less than two minutes left. If time runs out, nothing is shared and you can start again.', { glyph: 'clock' }),
      clock(),
      live && h('div.panel.stack', run.start.link && h('p.strong', 'If no terminal opened, copy this command:'), command(run.start.command), run.start.link && h('p', h('a.link', { href: run.start.link, 'data-keep': 'again' }, 'Open Claude Code again')), h('p.small.faint', 'The first time, your agent asks you to allow the two NeedHound tools.')),
      h('div.row-btns', button('Stop this run', stop, { glyph: 'stop' })), h('p.small.faint', live ? 'Nobody has read the text yet. If you stop now, nothing is shared.' : 'Stopping blocks a later result. It cannot take back the text.')],
    [shared(), live ? gate('now', run.client ? `${who()} is connected` : `Waiting for ${inside()}`, h('p', run.client ? 'It has not read the text yet.' : 'NeedHound does not start it for you.'), { word: 'waiting' }) : gate('open', `${who()} read the text`, h('p.soft', `${sentence(at(run.read_at))}. It named itself ${named(run.client)}.`)),
      result(), gate('later', 'You decide on each idea', h('p', 'Nothing is saved, dismissed or built for you.'), { back: true })])
  }

  const cost = () => `${who()} had already read the text. It cannot be taken back, and the run may count toward your plan.`
  const NOBODY = 'Nothing was read. The text was never shared.'
  const LAST = () => run.refused ? ` NeedHound refused its last result. ${run.refused}` : ''
  const ENDS = {
    nothing: ['Not enough evidence', () => run.result?.reason ?? 'The agent found no idea it could support.'],
    expired: ['The time ran out', () => !run.read_at ? NOBODY : run.allow_result ? `${who()} read the text but returned nothing in 15 minutes. The text cannot be taken back, and the run may count toward your plan.${LAST()}` : `${who()} read the text and its access has ended. You did not allow a result, so its answer is only there.`],
    stopped: ['You stopped this run', () => run.read_at ? `${cost()} No result can arrive.` : NOBODY],
    changed: ['This run ended early', () => `${run.refused} ${run.read_at ? `${cost()} No result can arrive.` : NOBODY}`],
    disconnected: ['The agent closed', () => run.allow_result ? `${who()} read the text and closed before it returned a result. Nothing was saved.${LAST()}` : `${who()} read the text and closed. You did not allow a result, so its answer is only there.`],
    interrupted: ['NeedHound restarted during this run', () => run.read_at ? 'The text was already read. No result can arrive, and NeedHound does not send it again.' : 'Nothing was read. NeedHound does not send it again.'],
    removed: ['Nothing was saved', () => `The ${run.target.kind} was removed ${run.read_at ? 'while the agent worked, so there is no place for the result' : 'before anybody read the text'}.`]
  }
  // Only NeedHound itself gives a reason for a stop: the records behind the text changed.
  const ending = () => run.state === 'stopped' && run.refused ? 'changed' : run.state
  const again = () => run.target.kind === 'project' ? go('Choose evidence again', `/projects/${run.target.id}?next=read`, { kind: 'main' }) : run.target.kind === 'topic' ? go('Choose reports again', target()[1], { kind: 'main' }) : go('Try again', `/runs/new?idea=${run.target.id}`, { kind: 'main' })
  const stage = (state, name, detail) => h('li', { class: `is-${state}` }, h('span.strong', name), h('span.small', detail))
  const trailOf = () => h('ol.stages', { 'aria-label': 'What happened' },
    stage('done', run.read_at ? 'You shared the text' : 'You allowed the text', [bytes(run.bytes), ', ', time(run.started, at)]),
    run.read_at ? stage('done', `${who()} read it`, time(run.read_at)) : stage('stop', 'Nobody read it', time(run.ended)),
    run.read_at ? (run.state === 'done' ? stage('done', 'A result came back', time(run.ended)) : run.state === 'nothing' ? stage('done', 'It found no idea', time(run.ended)) : stage('stop', { expired: 'Time ran out', stopped: 'You stopped it', changed: 'The records changed', disconnected: 'The agent closed', interrupted: 'NeedHound restarted', removed: 'Nowhere to save it' }[ending()], time(run.ended))) : stage('never', 'No result', 'Not reached'))
  const items = () => run.target.kind === 'idea' ? 'The record of this idea' : run.items.length > 8 ? h('details', h('summary.link', count(run.items.length, 'item')), h('span.mono', run.items.join(', '))) : h('span.mono', run.items.join(', '))
  const record = () => h('section.run-record', h('h2', 'Record of this run'), facts([['For', run.target.name], ['Agent', run.client ? `${named(run.client)}, as it named itself` : name()], ['Result allowed', run.allow_result ? 'Yes, one' : 'No'], ['Items', items()], ['Your question', run.question], ['Text', `Not kept. NeedHound stores the size${run.question ? ', the item names and your question' : ' and the item names'} only.`]]))

  // What came back, in one heading, one text and the next step. New ideas get their own list instead.
  const LATE = 'A second, different result was refused. The first one is kept.'
  const story = (ideas, wait) => {
    const { kind, same, topic, reference, idea_id: id } = run.result ?? {}, page = target()
    const next = { candidate: () => go('Check the candidate', `/discover/${encodeURIComponent(topic)}/${reference}`, { kind: 'main' }), note: () => go('Read the note', `/ideas/${id}`, { kind: 'main' }) }[kind]
    if (same) return [run.late ? 'A different result was refused' : 'The same result as before', `${run.late ? 'You already had a result for exactly this text, so NeedHound kept that one. Change the text to ask for another.' : 'Your agent returned a result that you already have. Nothing new was saved.'}${kind === 'insufficient_evidence' ? ` It says: ${run.result.reason}` : ''}`,
      [next?.() ?? (ideas.length === 1 ? go('Open that result', `/ideas/${ideas[0].id}`, { kind: 'main' }) : go('Open that result', kind === 'insufficient_evidence' && run.target.kind === 'project' ? `${page[1]}/results/${reference}` : page[1], { kind: 'main' }))]]
    if (run.state === 'done' && next) return [kind === 'note' ? 'One note on your idea' : 'One candidate to check', kind === 'note' ? 'The note is the agent’s claim. NeedHound did not check it.' : 'Your agent returned a possible idea. Check it yourself before it becomes one.', [next()]]
    if (wait.length) return [`${count(wait.length, 'result')} to compare`, `You already have ideas for ${run.target.name}. Compare each result with them, then join it to one or keep it as a new idea.`, null]
    if (run.state === 'done') return ['The ideas were removed', 'They are no longer in your library.', [again()]]
    const [heading, text] = ENDS[ending()]
    return [heading, text(), run.state === 'removed' ? [go('Go to Home', '/', { kind: 'main' }), go('All projects', '/projects')] : [again(), go(run.target.kind === 'idea' ? 'Open the idea' : `Open ${page[0]}`, page[1])]]
  }
  const results = wait => wait.length > 0 && h('ul.ledger.run-wait', { 'aria-label': 'Results to compare' }, wait.map(({ snapshot }, index) => {
    const raw = store.library.pending.find(one => one.snapshot === snapshot), one = raw && idea({ ...raw, id: snapshot, revision: 1, history: [] }, store.library.projects)
    return one && h('li.entry', h('div', h('p.entry-title', one.title), h('p.small.faint', one.gapLine)), go('Compare', `/updates/${snapshot}`, { kind: index ? 'slim' : 'main slim', 'aria-label': `Compare ${one.title}` }))
  }))
  const ended = () => {
    const placed = run.result?.kind === 'ideas' ? run.result.ideas : [], wait = placed.filter(one => !one.id), joined = placed.filter(one => one.id && one.snapshot)
    const ideas = [...new Set(placed.map(one => one.id))].map(id => store.library.ideas.find(raw => raw.id === id)).filter(Boolean).map(raw => idea(raw, store.library.projects))
    const top = (heading, text, actions, side) => h('div.run-top', back(target()[0], target()[1]), h('div.head', h('h1', { tabindex: -1 }, heading), side && h('div.push.row-btns', side)), text && h('p.lead', text), trailOf(), actions && h('div.row-btns', actions))
    if (!ideas.length || run.result.same) { const [heading, text, actions] = story(ideas, wait); return h('div.plain', top(heading, `${text}${run.late && !run.result?.same ? ` ${LATE}` : ''}`, actions), results(wait), record()) }
    const lead = [wait.length && `${count(wait.length, 'more result')} to compare with your ideas.`, joined.length && `You joined ${joined.length === placed.length ? 'this result' : count(joined.length, 'result')} to an idea you had.`, run.late && LATE].filter(Boolean).join(' ')
    return h('div.map.run-map', river(), h('div.run-band', top(`${count(ideas.length, joined.length ? 'idea' : 'new idea')} for ${run.target.name}`, lead, null, [go(`Open ${run.target.name}`, target()[1]), go('Go to Home', '/', { kind: 'main' })])), h('div.cols.map-head', h('p', 'What was reported'), h('p', 'The gap'), h('p', 'Decide now or later')), ideaRows({ items: ideas, keepsAll: true, label: 'New ideas' }), h('div.run-foot', results(wait), record()))
  }
  // A new state takes the focus to its title, but only from this screen.
  const draw = moved => {
    const page = run.ended ? ended() : active(), mine = root.contains(document.activeElement) || document.activeElement === document.body
    if (!moved) return redraw(root, page)
    put(root, page); const title = root.querySelector('h1')
    if (mine) title.focus({ preventScroll: true }); else announce(title.textContent)
  }
  put(root, run.ended ? ended() : active())
  ctx.changed = reload
  const watch = (name, act) => { const hear = () => root.isConnected ? act() : changes.removeEventListener(name, hear); changes.addEventListener(name, hear) }
  watch('expired', reload)
  watch('state', () => { if (!run.ended && soon() && !late) draw() })
  // Safari drops requests that are on their way when a link to a program opens, and it loads no more fonts, so it opens last.
  if (draft.opening === run.id) { draft.opening = null; Promise.allSettled([...document.fonts].map(face => face.load())).then(() => { if (root.isConnected && run.start?.link) location.href = run.start.link }) }
  return root
}
