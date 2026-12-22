import { h, put, button, go, act, link, back, icon, page, card, time, say, seg, field, notice, command, facts, empty, redraw, waiting, focus } from '../ui.js'
import { get, prepare, approve, cancel } from '../api.js'
import { need, refresh, store, changes } from '../state.js'
import { idea } from '../model.js'
import { gate, step, steps, AGENTS, RETURN, reader } from '../gates.js'
import { draft } from '../draft.js'
import { ideaRows, rowsHead } from '../rows.js'
import { bytes, size, weight, count, at, left, now, list, sentence } from '../format.js'

const LIMIT = 16384, NAMES = ['package.json', 'Cargo.toml', 'pyproject.toml']
export const section = data => ({ discover: 'discover', topic: 'discover', idea: 'ideas' })[data?.run?.target.kind ?? data?.kind] ?? 'projects'
export const place = data => data?.run?.target.kind === 'project' ? data.run.target.id : data?.project?.id
export const title = data => data.run ? `Run for ${data.run.target.name}` : 'Share with your agent'
const projectOf = id => store.projects.find(one => one.id === id)
const way = at => steps('Steps of a run', ['Choose', 'Review and share', 'Agent run'], at)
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
  if (!memory) return put(root, step({ crumb: back(home[0], home[1]), aside: way(0), title: kind === 'project' ? 'Read the files again first' : 'Choose reports first', note: 'Nothing was shared.' },
    h('section.card', h('div.empty', h('span.empty-mark', icon('timer', 20)), h('p', kind === 'project' ? 'NeedHound keeps the text of your files in memory for 30 minutes and never writes it down. That time is over, or NeedHound restarted.' : 'Your choice of reports was kept in memory only, and it is gone.'), h('div.row-btns', kind === 'project' ? go('Read again', `/projects/${project.id}?next=read`, { kind: 'main' }) : go('Choose reports', home[1], { kind: 'main' })))),
    [kind === 'project' ? gate('later', 'Read your files once', h('p', 'You approve the exact files again.')) : gate('later', 'Choose two or three reports'), gate('later', 'Share the text you choose', h('p', 'You see the exact text first.')), RETURN()]))
  memory.chosen ??= new Set(kind === 'project' ? read.items.filter(one => one.state === 'shared').map(one => one.id) : [])
  memory.question ??= ''
  memory.agent ??= data.agents.find(one => one.added && one.signed_in)?.agent ?? 'claude'
  let offer = null, allow = false, trouble = null

  const chosen = () => kind === 'project' ? read.items.filter(one => memory.chosen.has(one.id)) : kind === 'discover' ? picked.reports : [item]
  const used = () => chosen().reduce((sum, one) => sum + weight(one.excerpt ?? one.text ?? JSON.stringify(item.raw.recommendation ?? item.raw.analysis?.reply ?? '')), 0) + weight(memory.question)
  const from = kind === 'project' ? gate('open', 'You allowed one read', h('p', `${list(read.files)}, ${at(read.at)}. ${count(read.items.length, 'item')} found.`)) : kind === 'discover' ? gate('open', 'You searched public reports', h('p', `You chose ${count(picked.reports.length, 'report')}.`)) : gate('open', 'This idea is in your library', h('p', `Revision ${item.revision}.`))

  const choose = () => {
    const question = h('textarea.input', { rows: 3, maxlength: 1000, 'data-keep': 'question', placeholder: kind === 'project' ? 'For example: Why does our CI cache miss?' : 'For example: Is there a tool that already does this?', oninput: event => { memory.question = event.target.value; totals() } })
    question.value = memory.question
    const total = h('p.total', { role: 'status' }), next = button('Review the exact text', review, { kind: 'main is-wide', keep: 'review' }), hint = h('div.slot'), level = h('i'), meter = h('div.meter', { role: 'meter', 'aria-label': 'Size of the text', 'aria-valuemin': 0, 'aria-valuemax': LIMIT }, level)
    const totals = () => {
      const picks = chosen(), sum = used(), weak = kind === 'project' && picks.length > 0 && picks.every(one => NAMES.includes(one.file))
      total.textContent = `${kind === 'project' ? `${picks.length} of ${read.items.length} items selected. ` : ''}${size(sum)} of 16 KB used.`
      level.style.width = `${Math.min(100, sum / LIMIT * 100)}%`; meter.setAttribute('aria-valuenow', Math.min(sum, LIMIT)); meter.setAttribute('aria-valuetext', `${size(sum)} of 16 KB`); meter.classList.toggle('is-over', sum > LIMIT)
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
    // The line follows the ticks, so it never says that something is selected when it is not.
    const before = kind === 'project' ? read.items.filter(one => one.state === 'shared') : [], note = h('p')
    const heads = () => { note.textContent = !memory.chosen.size ? 'Nothing is selected yet. Only what you select goes into the text.' : before.length && before.every(one => memory.chosen.has(one.id)) ? 'What you shared before is already selected. Only selected items go into the text.' : 'Only the items you select go into the text.'; files.forEach((name, index) => { const mine = read.items.filter(one => one.file === name && usable(one)), all = mine.length && mine.every(one => memory.chosen.has(one.id)); buttons[index].textContent = all ? 'Clear' : 'Select all'; buttons[index].setAttribute('aria-label', `${all ? 'Clear' : 'Select all'} in ${name}`) }) }
    const every = kind === 'project' ? read.items.filter(usable) : [], all = every.length > 0 && every.every(one => memory.chosen.has(one.id))
    const sheet = kind === 'project' ? h('div.sheet', { tabindex: 0, role: 'group', 'aria-label': 'Items found in your files' }, files.map((name, index) => [h('div.group', icon('file'), h('span.mono', name), h('span.push', buttons[index])), h('ul.ticks', read.items.filter(one => one.file === name).map(tick))]))
      : kind === 'discover' ? h('div.sheet', { tabindex: 0, role: 'group', 'aria-label': 'Chosen reports' }, h('ul.ticks', picked.reports.map(one => h('li', h('div.tick', { class: 'is-fixed' }, icon('check'), h('span.strong', one.title), h('span.aside', time(one.published, value => at(value).split(',')[0])), h('span.more-text', one.excerpt))))))
      : h('pre.sheet', { tabindex: 0, 'aria-label': 'The idea record' }, JSON.stringify(item.raw.recommendation ?? item.raw.analysis.reply, null, 2))
    heads(); totals()
    return step({ crumb: back(home[0], home[1]), aside: way(0), title: { idea: 'Ask an agent to check this idea', discover: 'Ask an agent about these reports' }[kind] ?? 'Choose what your agent may read',
      note: kind === 'project' ? note : kind === 'discover' ? 'They go into the text with their titles and dates.' : 'The whole record of this idea goes into the text. There is nothing to select.' },
    card({ project: 'Text in your files', discover: 'Reports', idea: 'Record' }[kind], { more: kind === 'project' ? button(all ? 'Clear all' : 'Select everything', () => { all ? memory.chosen.clear() : every.forEach(one => memory.chosen.add(one.id)); draw() }, { kind: 'slim quiet', keep: 'everything' }) : kind === 'discover' && link('Change the reports', home[1]) }, sheet),
    [from, gate('now', kind === 'project' ? 'Choose the text' : 'Add a question', [field('Your question (optional)', question, 'Your own words, up to 1,000 bytes. The agent reads them with the text.'), h('div.used', meter, total), hint, trouble && say(trouble, { kind: 'alert' }), next]),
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
      gate('now', 'For a short time', h('p', `You have 10 minutes to start the agent, then 15 minutes ${allow ? 'for the result' : 'until its access ends'}.`), { glyph: 'timer' }),
      gate(allow ? 'open' : 'later', 'What may come back', h('label.pick.is-switch', h('span', h('span.strong', 'Allow one result'), h('span.pick-note', allow ? 'It can save one result here. It cannot decide for you.' : `Off. No idea can come back to NeedHound. You read the answer in ${name === 'Your agent' ? 'your agent' : name} only.`)), result), { word: allow ? 'on' : 'off' }),
      h('div.gate-act', button(allow ? `Share and ${opens}` : 'Share without a result', send, { kind: 'main is-wide', keep: 'share', disabled: Boolean(trouble) }), h('p.small.faint', `Shares ${bytes(offer.bytes)} and ${opens.replace('open', 'opens').replace('copy', 'copies')}.`))]
    return step({ crumb: button(h('span.clip', kind === 'project' ? 'Choose the text' : 'Add a question'), () => leave(), { kind: 'quiet back', glyph: 'left', keep: 'back' }), aside: way(1), title: 'Read the exact text', note: !offer.text ? 'Sharing is blocked, so there is no text to read yet.' : kind === 'project' ? `This is everything your agent gets from NeedHound about ${project.name}.` : 'This is everything your agent gets from NeedHound.' },
      [trouble && say(trouble.text, { kind: 'alert', actions: button('Prepare it again', review) }),
        offer.previous && !trouble && say(`You already have a result for exactly this text, from ${at(offer.previous.recorded)}.`, { actions: [go('Open that result', offer.previous.link, { kind: 'slim' }), button('Change the text', () => leave(), { kind: 'slim quiet' })] }),
        offer.text && card('Exact text', { more: [h('span.card-note', bytes(offer.bytes)), h('span.state', icon('lock', 14), 'Nothing is shared yet')] }, sheetOf()),
        !offer.text && !trouble && h('section.card', empty('lock', 'No text was prepared', 'NeedHound writes the exact text only while sharing is allowed. What you chose stays selected.'))],
      [gate('open', kind === 'project' ? `You chose ${count(chosen().length, 'item')}` : kind === 'discover' ? `You chose ${count(chosen().length, 'report')}` : 'You chose this idea', h('p', act('Change', () => leave()))), ask])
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
  const items = () => count(run.items.length, run.target.kind === 'topic' ? 'report' : run.target.kind === 'idea' ? 'record' : 'item')
  const stage = (state, name, ...detail) => h('li', { class: `is-${state}` }, h('div', h('h3', name), detail))
  const record = () => facts([['For', h('a.quiet-link', { href: target()[1], 'data-keep': 'target' }, target()[0])], ['Agent', run.client ? [name(), h('small', `Named itself ${run.client.name} ${run.client.version}`)] : name()], ['Result', run.allow_result ? 'One is allowed' : 'Not allowed'], ['Shared', [bytes(run.bytes), h('small', run.target.kind === 'idea' ? 'The record of this idea' : h('span.mono', run.items.join(', ')))]], run.question && ['Question', run.question]])

  // The question appears by itself, so a click that was already on its way must not answer it.
  let asked = null, since = 0
  const settled = () => performance.now() - since > 700
  const active = () => {
    if (run.asking?.name !== asked) { asked = run.asking?.name; since = performance.now() }
    const late = run.expires - now() < 120, live = run.state === 'waiting'
    const lead = live ? { claude: ['Press Enter in Claude Code', 'A terminal should open with the prompt filled in. Nothing happens until you press Enter.'], codex: ['Start Codex', `${draft.copied === run.id ? 'The command is copied.' : 'Copy the command below.'} Paste it into a terminal and press Enter.`], other: ['Start your agent', 'Paste this prompt into an agent that has the NeedHound tools.'] }[run.agent] : [`${who()} is working`, run.allow_result ? 'The result appears here. You can leave this screen and keep using NeedHound.' : 'It has the text, but it cannot send a result back.']
    const agent = name() === 'Your agent' ? 'your agent' : name(), whole = live ? 600 : 900, rest = Math.max(0, run.expires - now()), level = h('i', { 'data-ends': run.expires, 'data-whole': whole }); level.style.width = `${Math.min(100, rest / whole * 100)}%`
    return page({ crumb: back(target()[0], target()[1]), aside: way(2), title: lead[0], note: lead[1], acts: button('Stop this run', stop, { glyph: 'stop' }), kind: 'is-step' }, h('div.step', h('div.step-main',
      run.asking && say(`A client named “${run.asking.name}”, version ${run.asking.version}, asked for this text. You chose ${name()}. Let it read only if you started it.`, { kind: 'alert', title: 'Another program wants to read this', actions: [button('Let it read', () => settled() && change({ client: 'allow', name: run.asking.name })), button('Refuse', () => settled() && change({ client: 'refuse', name: run.asking.name }))] }),
      run.refused && say(`NeedHound could not accept it. ${run.refused} The agent can correct it and try again.`, { title: 'A result was refused', kind: 'warn' }),
      live && late && say('Less than two minutes left. If time runs out, nothing is shared and you can start again.', { glyph: 'timer', kind: 'warn' }),
      live && card(run.start.link ? 'If no terminal opened, copy this command' : 'Run this command in a terminal', {}, h('div.card-pad.stack', command(run.start.command), h('p.small.faint', run.start.link && [h('a.link', { href: run.start.link, 'data-keep': 'again' }, 'Open Claude Code again'), '. '], 'The first time, your agent asks you to allow the two NeedHound tools.'))),
      card('This run', {}, h('ol.flow',
        stage('done', run.read_at ? 'You shared this text' : 'You allowed this text', h('p', `${bytes(run.bytes)}, ${items()}, ${at(run.started)}`)),
        live ? stage('now', run.client ? `${name()} is connected` : `Waiting for ${agent}`, h('p', run.client ? 'It has not read the text yet.' : 'NeedHound does not start it for you.')) : stage('done', `${who()} read the text`, h('p', sentence(at(run.read_at)))),
        run.allow_result ? stage(live ? 'later' : 'now', live ? 'One result may come back' : 'Waiting for one result', h('p', 'You allowed it for this run only.')) : stage(live ? 'later' : 'now', 'No result may come back', h('p', `The answer stays in ${agent}.`), h('div.row-btns', button('Allow one result', () => change({ allow_result: true }), { kind: live ? 'slim' : 'slim main' }))),
        stage('later', 'You decide on each idea', h('p', 'Nothing is saved, dismissed or built for you.'))))),
      h('aside.step-side', { 'aria-label': 'About this run' }, h('section.card', h('div.clock', { class: late && 'is-late' }, h('p.clock-name', icon('timer'), live ? 'Left to start the agent' : run.allow_result ? 'Left for the result' : 'Left until its access ends'), h('p.clock-time', { 'data-until': run.expires }, left(rest)), h('div.meter', { 'aria-hidden': 'true' }, level)), h('div.card-pad.is-line', record())),
        h('p.small.faint.after-cards', live ? 'Nobody has read the text yet. If you stop now, nothing is shared.' : 'Stopping blocks a later result. It cannot take back the text.'))))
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
  const happened = () => h('ol.flow', { 'aria-label': 'What happened' },
    stage('done', run.read_at ? 'You shared the text' : 'You allowed the text', h('p', bytes(run.bytes), ', ', items(), ', ', time(run.started, at))),
    run.read_at ? stage('done', `${who()} read it`, h('p', time(run.read_at))) : stage('stop', 'Nobody read it', h('p', time(run.ended))),
    run.read_at ? (run.state === 'done' ? stage('done', 'A result came back', h('p', time(run.ended))) : run.state === 'nothing' ? stage('done', 'It found no idea', h('p', time(run.ended))) : stage('stop', { expired: 'Time ran out', stopped: 'You stopped it', disconnected: 'The agent closed', interrupted: 'NeedHound restarted', removed: 'Nowhere to save it' }[run.state], h('p', time(run.ended)))) : stage('later', 'No result', h('p', 'Not reached')))

  const ended = () => {
    const kind = run.state === 'done' ? run.result?.kind : null, ideas = kind === 'ideas' ? run.result.ideas.map(one => store.library.ideas.find(raw => raw.id === one.id)).filter(Boolean).map(raw => idea(raw, store.library.projects)) : []
    const similar = run.result?.ideas?.find(one => one.snapshot)
    const [heading, text, actions] = ideas.length ? [`${count(ideas.length, 'new idea')} for ${run.target.name}`, run.late ? 'A second, different result was refused. The first one is kept.' : 'Decide now or later. Nothing is decided for you.', [go('Go to Home', '/'), go(`Open ${run.target.name}`, target()[1], { kind: 'main' })]]
      : kind === 'candidate' ? ['One candidate to check', 'Your agent returned a possible idea. Check it yourself before it becomes one.', [go('Check the candidate', `/discover/${encodeURIComponent(run.result.topic)}/${run.result.reference}`, { kind: 'main' })]]
      : kind === 'note' ? ['One note on your idea', 'The note is the agent’s claim. NeedHound did not check it.', [go('Read the note', `/ideas/${run.result.idea_id}`, { kind: 'main' })]]
      : similar ? ['This looks like an idea you have', 'Compare the two, then keep them apart or join them.', [go('Compare', `/updates/${similar.snapshot}`, { kind: 'main' })]]
      : run.result?.same ? ['The same result as before', 'Your agent returned a result that you already have. Nothing new was saved.', [go('Open that result', target()[1], { kind: 'main' })]]
      : kind === 'ideas' ? ['The ideas were removed', 'They are no longer in your library.', [again()]]
      : [ENDS[run.state][0], ENDS[run.state][1](), run.state === 'removed' ? [go('All projects', '/projects'), go('Go to Home', '/', { kind: 'main' })] : [go(run.target.kind === 'idea' ? 'Open the idea' : `Open ${target()[0]}`, target()[1]), again()]]
    return page({ crumb: back(target()[0], target()[1]), title: heading, note: text, acts: actions, kind: 'is-step' }, h('div.step', h('div.step-main',
      ideas.length > 0 && h('section.card.is-list', { 'aria-label': 'New ideas' }, rowsHead({ own: true }), ideaRows({ items: ideas, own: true, states: true, leaves: () => false, label: 'New ideas' })), card('What happened', {}, happened())),
      h('aside.step-side', { 'aria-label': 'Record of this run' }, card('Record of this run', {}, h('div.card-pad', record()), h('p.card-text.small.faint', 'The text is not kept. NeedHound stores its size and the item names only.')))))
  }
  const draw = first => { const next = run.ended ? ended() : active(); if (!first) return redraw(root, next); put(root, next); root.querySelector('h1')?.focus({ preventScroll: true }) }
  put(root, run.ended ? ended() : active())
  ctx.changed = reload
  const over = () => { if (root.isConnected) reload().catch(() => {}); else changes.removeEventListener('expired', over) }
  changes.addEventListener('expired', over)
  return root
}
