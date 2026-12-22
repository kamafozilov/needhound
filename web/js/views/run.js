import { h, put, button, go, act, link, back, icon, badge, time, say, seg, field, notice, copy, command, facts, redraw, waiting, focus } from '../ui.js'
import { api, get, prepare, approve, cancel } from '../api.js'
import { need, refresh, store, changes } from '../state.js'
import { idea } from '../model.js'
import { gate, crossing, AGENTS, RETURN, reader } from '../gates.js'
import { draft } from '../draft.js'
import { ideaRows } from '../rows.js'
import { river } from './home.js'
import { bytes, size, weight, count, at, left, now, list, sentence } from '../format.js'

const LIMIT = 16384, NAMES = ['package.json', 'Cargo.toml', 'pyproject.toml']
export const section = data => ({ discover: 'discover', topic: 'discover', idea: 'home' })[data?.run?.target.kind ?? data?.kind] ?? 'projects'
export const title = data => data.run ? `Run for ${data.run.target.name}` : 'Share with your agent'
const projectOf = id => store.projects.find(one => one.id === id)
const PLAN = { claude: ['Claude Code uses your own plan. NeedHound cannot see your limits or charges.', 'Type /usage in Claude Code to check.'], codex: ['Codex uses your own plan. NeedHound cannot see your limits or charges.', 'Type /status in Codex to check.'], other: ['Your agent may use a paid plan. NeedHound cannot see its limits or charges.', 'Check them in that agent.'] }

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
  const memory = kind === 'project' ? read : kind === 'discover' ? picked : (item.draft ??= {})
  if (!memory) return root.append(crossing([back(home[0], home[1]), h('h1', kind === 'project' ? 'Read the files again first' : 'Choose reports first'), h('p.lead', kind === 'project' ? 'NeedHound keeps the text of your files in memory for 30 minutes and never writes it down. That time is over, or NeedHound restarted.' : 'Your choice of reports was kept in memory only, and it is gone.'), h('div.row-btns', kind === 'project' ? go('Read again', `/projects/${project.id}?next=read`, { kind: 'main' }) : go('Choose reports', home[1], { kind: 'main' }))],
    [kind === 'project' ? gate('later', 'Read your files once', h('p', 'You approve the exact files again.')) : gate('later', 'Choose two or three reports'), gate('later', 'Share the text you choose', h('p', 'Nothing was shared.')), RETURN()])), root
  memory.chosen ??= new Set(kind === 'project' ? read.items.filter(one => one.state === 'shared').map(one => one.id) : [])
  memory.question ??= ''
  memory.agent ??= data.agents.find(one => one.added && one.signed_in)?.agent ?? 'claude'
  let offer = null, allow = false, trouble = null

  const chosen = () => kind === 'project' ? read.items.filter(one => memory.chosen.has(one.id)) : kind === 'discover' ? picked.reports : [item]
  const used = () => chosen().reduce((sum, one) => sum + weight(one.excerpt ?? one.text ?? JSON.stringify(item.raw.recommendation ?? item.raw.analysis?.reply ?? '')), 0) + weight(memory.question)
  const from = kind === 'project' ? gate('open', 'You allowed one read', h('p.soft', `${list(read.files)}, ${at(read.at)}. ${count(read.items.length, 'item')} found.`)) : kind === 'discover' ? gate('open', 'You searched public reports', h('p.soft', `You chose ${count(picked.reports.length, 'report')}.`)) : gate('open', 'This idea is in your library', h('p.soft', `Revision ${item.revision}.`))

  const choose = () => {
    const question = h('textarea.input', { rows: 3, maxlength: 1000, 'data-keep': 'question', placeholder: kind === 'project' ? 'For example: Why does our CI cache miss?' : 'For example: Is there a tool that already does this?', oninput: event => { memory.question = event.target.value; totals() } })
    question.value = memory.question
    const total = h('p', { role: 'status' }), next = button('Review the exact text', review, { kind: 'main', keep: 'review' }), hint = h('div')
    const totals = () => {
      const picks = chosen(), sum = used(), weak = kind === 'project' && picks.length > 0 && picks.every(one => NAMES.includes(one.file))
      total.textContent = `${kind === 'project' ? `${picks.length} of ${read.items.length} items selected. ` : ''}${size(sum)} of 16 KB used.`
      const stop = !picks.length ? 'Select at least one item.' : sum > LIMIT ? 'This is more than 16 KB. Clear an item or shorten the question.' : null
      next.setAttribute('aria-disabled', String(Boolean(stop))); next.stop = stop
      put(hint, sum > LIMIT ? say(stop, { kind: 'alert' }) : weak ? say('You selected only names and counts. They rarely show a problem, so ideas will be weak. Add a passage from the README.') : null)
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
      : h('pre.sheet', { tabindex: 0, 'aria-label': 'The idea record' }, JSON.stringify(item.raw.recommendation ?? item.raw.analysis.reply, null, 2))
    heads(); totals()
    return crossing([back(home[0], home[1]),
      h('div.side-head', h('h1', { tabindex: -1 }, { idea: 'Ask an agent to check this idea', discover: 'Ask an agent about these reports' }[kind] ?? 'Choose what your agent may read'), h('p.lead', kind === 'project' ? (memory.chosen.size ? 'Items you shared before start selected. Only selected items go into the text.' : 'Nothing is selected yet. Only what you select goes into the text.') : kind === 'discover' ? 'They go into the text with their titles and dates.' : 'The whole record of this idea goes into the text. There is nothing to select.')),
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
      trouble = error.code === 'stale' ? 'The search changed since you chose these reports. Go back and choose again.' : error.message; draw()
    }
  }
  const sheetOf = () => h('pre.sheet', { tabindex: 0, 'aria-label': 'Exact text to share' }, offer.text)
  const share = () => {
    const agent = data.agents.find(one => one.agent === memory.agent), name = AGENTS[memory.agent], ready = memory.agent === 'other' || agent?.added, busy = store.state.run
    const opens = memory.agent === 'claude' ? 'open Claude Code' : memory.agent === 'codex' ? 'copy the command' : 'copy the prompt'
    const choice = seg('Agent', [['claude', 'Claude Code'], ['codex', 'Codex'], ['other', 'Other']], memory.agent, value => { memory.agent = value; draw() })
    const result = h('input.switch', { type: 'checkbox', role: 'switch', checked: allow, 'data-keep': 'allow', onchange: event => { allow = event.target.checked; draw() } })
    draft.back = { name: home[0], agent: memory.agent, href: `/runs/new?${kind === 'project' ? 'project' : kind === 'discover' ? 'topic' : 'idea'}=${encodeURIComponent(kind === 'project' ? project.id : kind === 'discover' ? data.topic : item.id)}&step=text` }
    let ask
    if (offer.blocked || store.state.settings.sharing_blocked) ask = [gate('now', 'Sharing is blocked', [h('p', 'You blocked sharing in Settings. Nothing leaves NeedHound until you allow it again.'), h('div.row-btns', go('Open sharing settings', '/settings/sharing', { kind: 'main' }))]), RETURN()]
    else if (busy) ask = [gate('now', 'Another run is open', [h('p', `${AGENTS[busy.agent]} still has access to the text for ${busy.target.name}. Only one run can be open.`), h('div.row-btns', go('Open that run', `/runs/${busy.id}`, { kind: 'main' }), button('Stop that run', async () => { await approve(`/runs/${busy.id}/stop`); await refresh('state'); draw() }))]), RETURN()]
    else if (!ready) ask = [gate('now', `Connect ${name} first`, [choice, h('p', `${name} does not know NeedHound yet. Your text stays here while you connect it.`), h('div.row-btns', go(`Connect ${name}`, '/settings/agents?back=text', { kind: 'main' }))]), RETURN()]
    else ask = [
      gate('now', `Share this text once with ${name === 'Your agent' ? 'your agent' : name}`, [choice, h('p', PLAN[memory.agent][0], ' ', PLAN[memory.agent][1], ' If you have extra credits, a run may use them.'), h('p', memory.agent === 'other' ? 'Your agent' : name, ' may send the text to its provider. It also keeps its own tools, and NeedHound cannot limit them.')]),
      gate(allow ? 'open' : 'later', 'Allow one result back', [h('label.pick', result, h('span', h('span.strong', 'Allow one result'), h('br'), h('span.soft', allow ? 'It can save one result here. It cannot decide for you.' : `Off. No idea can come back to NeedHound. You read the answer in ${name === 'Your agent' ? 'your agent' : name} only.`)))], { back: true, word: allow ? 'on' : 'off' }),
      h('div.act', h('div.row-btns', button(allow ? `Share and ${opens}` : 'Share without a result', send, { kind: 'main', keep: 'share', disabled: Boolean(trouble) }), button('Back', () => leave(), { kind: 'quiet', keep: 'back-to-choice' })), h('p.small.faint', `Shares ${bytes(offer.bytes)} and ${opens.replace('open', 'opens').replace('copy', 'copies')}. `, `You have 10 minutes to start the agent, then 15 minutes ${allow ? 'for the result' : 'until its access ends'}.`))]
    return crossing([
      h('div.side-head', h('h1', { tabindex: -1 }, 'Read the exact text'), h('p.lead', !offer.text ? 'Sharing is blocked, so there is no text to read yet.' : kind === 'project' ? `This is everything your agent gets from NeedHound about ${project.name}.` : 'This is everything your agent gets from NeedHound.')),
      trouble && say(trouble.text, { kind: 'alert', actions: button('Prepare it again', review) }),
      offer.previous && !trouble && say(`You already have a result for exactly this text, from ${at(offer.previous.recorded)}.`, { actions: [go('Open that result', offer.previous.link), button('Change the text', () => leave(), { kind: 'quiet' })] }),
      offer.text && sheetOf(), offer.text && h('div.sheet-foot', h('p', bytes(offer.bytes)), h('p', 'Nothing is shared yet'))],
    [gate('open', kind === 'project' ? `You chose ${count(chosen().length, 'item')}` : kind === 'discover' ? `You chose ${count(chosen().length, 'report')}` : 'You chose this idea', h('p.soft', act('Change', () => leave()))), ask])
  }
  const leave = () => { const old = offer; offer = trouble = null; draw(true); if (old?.nonce) cancel('/runs', { nonce: old.nonce }).catch(() => {}) }
  const send = async event => {
    const trigger = event.currentTarget; trigger.disabled = true
    try {
      const run = await approve('/runs', { nonce: offer.nonce, agent: memory.agent, allow_result: allow })
      if (run.start?.link) location.href = run.start.link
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
  const draw = first => { if (!first) return redraw(root, offer ? share() : choose()); put(root, offer ? share() : choose()); scrollTo(0, 0); root.querySelector('h1').focus({ preventScroll: true }) }
  put(root, choose())
  if (ctx.query.get('step') === 'text') review()
  ctx.changed = () => { if (offer) draw() }
  return root
}

// An open or finished run
const open = (first, ctx) => {
  const root = h('div.fill'); let run = first
  const target = () => run.target.kind === 'project' ? [run.target.name, `/projects/${run.target.id}`] : run.target.kind === 'topic' ? [run.target.name, `/discover/${encodeURIComponent(run.target.id)}`] : [run.target.name, `/ideas/${run.target.id}`]
  const name = () => AGENTS[run.agent], who = () => reader(run)
  const change = async body => { try { run = await prepare(`/runs/${run.id}`, body); await refresh('state'); draw() } catch (error) { notice(error.code === 'stale' ? 'This run already ended.' : error.message, { kind: 'alert' }); reload() } }
  const stop = async () => { try { run = await approve(`/runs/${run.id}/stop`) } catch {} await refresh('state'); draw(true) }
  const reload = async () => { const before = run.state; run = await get(`/runs/${run.id}`); await refresh('library'); draw(run.state !== before) }
  const clock = () => h('p.clock', h('strong.nums', { 'data-until': run.expires }, left(run.expires - now())), h('span', run.state === 'waiting' ? 'left to start the agent' : run.allow_result ? 'left for the result' : 'left until its access ends'))
  const shared = () => gate('open', run.read_at ? 'You shared this text' : 'You allowed this text', h('p.soft', `${bytes(run.bytes)}, ${count(run.items.length, run.target.kind === 'topic' ? 'report' : run.target.kind === 'idea' ? 'record' : 'item')}, ${at(run.started)}`))
  const result = () => run.allow_result ? gate('open', 'One result may come back', h('p.soft', 'You allowed it for this run only.'), { back: true })
    : gate(run.state === 'working' ? 'now' : 'later', 'No result may come back', [h('p', `The answer stays in ${name() === 'Your agent' ? 'your agent' : name()}.`), h('div.row-btns', button('Allow one result', () => change({ allow_result: true })))], { back: true })

  // The question appears by itself, so a click that was already on its way must not answer it.
  let asked = null, since = 0
  const settled = () => performance.now() - since > 700
  const active = () => {
    if (run.asking?.name !== asked) { asked = run.asking?.name; since = performance.now() }
    const late = run.expires - now() < 120, live = run.state === 'waiting'
    const lead = live ? { claude: ['Press Enter in Claude Code', 'A terminal should open with the prompt filled in. Nothing happens until you press Enter.'], codex: ['Start Codex', `${draft.copied === run.id ? 'The command is copied.' : 'Copy the command below.'} Paste it into a terminal and press Enter.`], other: ['Start your agent', 'Paste this prompt into an agent that has the NeedHound tools.'] }[run.agent] : [`${who()} is working`, run.allow_result ? 'The result appears here. You can leave this screen and keep using NeedHound.' : 'It has the text, but it cannot send a result back.']
    return crossing([
      back(target()[0], target()[1]), h('div.side-head', h('h1', { tabindex: -1 }, lead[0]), h('p.lead', lead[1])),
      run.asking && say(`A client named “${run.asking.name}”, version ${run.asking.version}, asked for this text. You chose ${name()}. Let it read only if you started it.`, { kind: 'alert', title: 'Another program wants to read this', actions: [button('Let it read', () => settled() && change({ client: 'allow', name: run.asking.name })), button('Refuse', () => settled() && change({ client: 'refuse', name: run.asking.name }))] }),
      run.refused && say(`NeedHound could not accept it. ${run.refused} The agent can correct it and try again.`, { title: 'A result was refused' }),
      live && late && say('Less than two minutes left. If time runs out, nothing is shared and you can start again.', { glyph: 'clock' }),
      clock(),
      live && h('div.panel.stack', run.start.link && h('p.strong', 'If no terminal opened, copy this command:'), command(run.start.command), run.start.link && h('p', h('a.link', { href: run.start.link, 'data-keep': 'again' }, 'Open Claude Code again')), h('p.small.faint', 'The first time, your agent asks you to allow the two NeedHound tools.')),
      h('div.row-btns', button('Stop this run', stop, { glyph: 'stop' })), h('p.small.faint', live ? 'Nobody has read the text yet. If you stop now, nothing is shared.' : 'Stopping blocks a later result. It cannot take back the text.')],
    [shared(), live ? gate('now', run.client ? `${name()} is connected` : `Waiting for ${name() === 'Your agent' ? 'your agent' : name()}`, h('p', run.client ? 'It has not read the text yet.' : 'NeedHound does not start it for you.'), { word: 'waiting' }) : gate('open', `${who()} read the text`, h('p.soft', `${sentence(at(run.read_at))}. It named itself ${run.client.name} ${run.client.version}.`)),
      result(), gate('later', 'You decide on each idea', h('p', 'Nothing is saved, dismissed or built for you.'), { back: true })])
  }
  const ENDS = {
    nothing: ['Not enough evidence', () => run.result?.reason ?? 'The agent found no idea it could support.'],
    expired: ['The time ran out', () => run.read_at ? `${who()} read the text but returned nothing in 15 minutes. The text cannot be taken back, and the run may count toward your plan.` : 'Nothing was read. The text was never shared.'],
    stopped: ['You stopped this run', () => run.read_at ? `${who()} had already read the text. It cannot be taken back, and the run may count toward your plan. No result can arrive.` : 'Nothing was read. The text was never shared.'],
    disconnected: ['The agent closed', () => `${who()} read the text and closed before it returned a result. Nothing was saved.`],
    interrupted: ['NeedHound restarted during this run', () => run.read_at ? 'The text was already read. No result can arrive, and NeedHound does not send it again.' : 'Nothing was read. NeedHound does not send it again.'],
    removed: ['Nothing was saved', () => `The ${run.target.kind === 'idea' ? 'idea' : 'project'} was removed while the agent worked, so there is no place for the result.`]
  }
  const again = () => run.target.kind === 'project' ? go('Choose evidence again', `/projects/${run.target.id}?next=read`, { kind: 'main' }) : run.target.kind === 'topic' ? go('Choose reports again', target()[1], { kind: 'main' }) : go('Try again', `/runs/new?idea=${run.target.id}`, { kind: 'main' })
  const stage = (state, name, detail) => h('li', { class: `is-${state}` }, h('span.strong', name), h('span.small', detail))
  const trailOf = () => h('ol.stages', { 'aria-label': 'What happened' },
    stage('done', run.read_at ? 'You shared the text' : 'You allowed the text', [bytes(run.bytes), ', ', time(run.started, at)]),
    run.read_at ? stage('done', `${who()} read it`, time(run.read_at)) : stage('stop', 'Nobody read it', time(run.ended)),
    run.read_at ? (run.state === 'done' ? stage('done', 'A result came back', time(run.ended)) : run.state === 'nothing' ? stage('done', 'It found no idea', time(run.ended)) : stage('stop', { expired: 'Time ran out', stopped: 'You stopped it', disconnected: 'The agent closed', interrupted: 'NeedHound restarted', removed: 'Nowhere to save it' }[run.state], time(run.ended))) : stage('never', 'No result', 'Not reached'))
  const record = () => h('section.run-record', h('h2', 'Record of this run'), facts([['For', target()[0]], ['Agent', run.client ? `${run.client.name} ${run.client.version}, as it named itself` : name()], ['Result allowed', run.allow_result ? 'Yes, one' : 'No'], ['Items', run.target.kind === 'idea' ? 'The record of this idea' : h('span.mono', run.items.join(', '))], ['Text', 'Not kept. NeedHound stores the size and the item names only.']]))

  const ended = () => {
    const kind = run.state === 'done' ? run.result?.kind : null, ideas = kind === 'ideas' ? run.result.ideas.map(one => store.library.ideas.find(raw => raw.id === one.id)).filter(Boolean).map(raw => idea(raw, store.library.projects)) : []
    const similar = run.result?.ideas?.find(one => one.snapshot)
    const top = (heading, text, actions, side) => h('div.run-top', back(target()[0], target()[1]), h('div.head', h('h1', { tabindex: -1 }, heading), side && h('div.push.row-btns', side)), text && h('p.lead', text), trailOf(), actions && h('div.row-btns', actions))
    if (ideas.length) return h('div.map.run-map', river(), h('div.run-band', top(`${count(ideas.length, 'new idea')} for ${run.target.name}`, run.late ? 'A second, different result was refused. The first one is kept.' : null, null, [go(`Open ${run.target.name}`, target()[1]), go('Go to Home', '/', { kind: 'main' })])), h('div.cols.map-head', h('p', 'What was reported'), h('p', 'The gap'), h('p', 'Decide now or later')), ideaRows({ items: ideas, keepsAll: true, label: 'New ideas' }), h('div.run-foot', record()))
    const [heading, text, actions] = kind === 'candidate' ? ['One candidate to check', 'Your agent returned a possible idea. Check it yourself before it becomes one.', [go('Check the candidate', `/discover/${encodeURIComponent(run.result.topic)}/${run.result.reference}`, { kind: 'main' })]]
      : kind === 'note' ? ['One note on your idea', 'The note is the agent’s claim. NeedHound did not check it.', [go('Read the note', `/ideas/${run.result.idea_id}`, { kind: 'main' })]]
      : similar ? ['This looks like an idea you have', 'Compare the two, then keep them apart or join them.', [go('Compare', `/updates/${similar.snapshot}`, { kind: 'main' })]]
      : run.result?.same ? ['The same result as before', 'Your agent returned a result that you already have. Nothing new was saved.', [go('Open that result', target()[1], { kind: 'main' })]]
      : kind === 'ideas' ? ['The ideas were removed', 'They are no longer in your library.', [again()]]
      : [ENDS[run.state][0], ENDS[run.state][1](), run.state === 'removed' ? [go('Go to Home', '/', { kind: 'main' }), go('All projects', '/projects')] : [again(), go(run.target.kind === 'idea' ? 'Open the idea' : `Open ${target()[0]}`, target()[1])]]
    return h('div.plain', top(heading, text, actions), record())
  }
  const draw = first => { const page = run.ended ? ended() : active(); if (!first) return redraw(root, page); put(root, page); root.querySelector('h1')?.focus({ preventScroll: true }) }
  put(root, run.ended ? ended() : active())
  ctx.changed = reload
  const over = () => { if (root.isConnected) reload().catch(() => {}); else changes.removeEventListener('expired', over) }
  changes.addEventListener('expired', over)
  return root
}
