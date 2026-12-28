// The whole service, in the browser, with fictional data. It answers with the shapes in section 6 of the contract.
import * as data from './data.js'
const { hex } = data

export const fresh = () => ({
  version: 41, started: Date.now(), settings: { theme: 'system', sharing_blocked: false }, welcome: false, runner: { active: false, failure: null },
  projects: data.projects().map(project => ({ ...project, schedule: { mode: 'manual', version: 0, pending: false, scope_changed: false, status: null, updated: null }, eligible: project.source === 'github' || project.name === 'Rivet' })),
  ideas: data.ideas(), pending: [], topics: data.topics(), topicOrder: ['webhook retries', 'api changelogs', 'email previews', 'csv exports'],
  results: baseResults(), runs: [], run: null, collecting: [], events: baseEvents(), offers: {}, reads: {}, shared: ['README.md#4', 'README.md#7'],
  agents: [
    { agent: 'claude', found: true, version: '2.1.354', signed_in: true, method: 'account', added: true, command_matches: true, seen: { at: data.at(0, 12, 3), name: 'claude-code', version: '2.1.354' }, checked: data.at(-4, 9, 30) },
    { agent: 'codex', found: true, version: '0.179.0', signed_in: true, method: 'account', added: false, command_matches: null, seen: null, checked: data.at(-4, 9, 30) }],
  folders: { next: 'kite', dialog: 1 }, port: 47600, faults: [], auto: true, speed: 1
})
const baseResults = () => {
  const ideas = data.ideas(), of = (project, name) => ideas.filter(idea => idea.project_id === project).map((idea, index) => ({ reference: hex(name + index, 24), recorded: idea.recorded_at, commit: idea.github?.commit ?? null, agent: idea.agent, ideas: [idea.id], reason: null }))
  return { [data.RIVET]: [...of(data.RIVET, 'rr'), { reference: hex('rr9', 24), recorded: data.sql(-11, 17, 5), commit: null, agent: 'codex', ideas: [], reason: 'The two selected items only name the dependencies and scripts. They do not describe a problem that someone has.' }], [data.TIDE]: of(data.TIDE, 'tr'), [data.FOLIO]: of(data.FOLIO, 'fr') }
}
const baseEvents = () => [
  ['run', 'Rivet', 0, 12, 1, 0, 12, 4, 'done', '1 idea returned', { left: 'Claude Code', bytes: 1284 }, 'rivet'],
  ['read', 'Rivet', 0, 11, 40, 0, 11, 40, 'done', 'README.md and package.json, 6 items found', null, 'rivet'],
  ['search', 'webhook retries', 0, 9, 0, 0, 9, 2, 'done', '3 GitHub issues and 3 Ask HN posts matched', { left: 'GitHub and hn.algolia.com', what: 'The words “webhook retries”' }, null],
  ['check', 'webhook retries', -1, 15, 30, -1, 15, 30, 'done', 'You confirmed the gap. It became an idea', null, null],
  ['run', 'webhook retries', -1, 15, 2, -1, 15, 10, 'done', '1 candidate returned', { left: 'Claude Code', bytes: 2210 }, null],
  ['read', 'harborlight/tide', -1, 9, 12, -1, 9, 12, 'done', 'README.md and Cargo.toml at commit ' + hex('tide-c', 7), { left: 'GitHub', what: 'The repository name' }, 'tide'],
  ['run', 'harborlight/tide', -3, 9, 0, -3, 9, 4, 'done', '1 idea returned', { left: 'Claude Code', bytes: 903 }, 'tide'],
  ['search', 'email previews', -7, 9, 0, -7, 9, 1, 'done', '3 GitHub issues and 3 Ask HN posts matched', { left: 'GitHub and hn.algolia.com', what: 'The words “email previews”' }, null],
  ['run', 'Rivet', -11, 17, 0, -11, 17, 5, 'nothing', 'Not enough evidence', { left: 'Codex', bytes: 212 }, 'rivet']
].map(([kind, target, d1, h1, m1, d2, h2, m2, outcome, text, out, project], index) => ({ id: `e${index}`, kind, target: { kind: project ? 'project' : 'topic', id: project ? data.projects().find(one => one.name.toLowerCase().includes(project)).id : target, name: target }, started: data.at(d1, h1, m1), ended: data.at(d2, h2, m2), outcome, text, left_computer: Boolean(out), out, link: kind === 'run' ? `/runs/old${index}` : project ? `/projects/${data.projects().find(one => one.name.toLowerCase().includes(project)).id}` : `/discover/${encodeURIComponent(target)}` }))

export let db = fresh()
export const setDb = next => { db = next }
export const now = () => data.BASE + (Date.now() - db.started) / 1000 + (db.skip ?? 0)
const stamp = () => new Date(now() * 1000).toISOString().slice(0, 19).replace('T', ' ')
const touch = () => { db.version++; save() }
let save = () => {}
export const onSave = handler => { save = handler }

class Fail { constructor(status, code, message, field) { Object.assign(this, { status, code, message, field }) } }
const fail = (...parts) => { throw new Fail(...parts) }
const STALE = 'Something changed since this screen was opened.', EXPIRED = 'This review expired.'
const nonce = () => Array.from(crypto.getRandomValues(new Uint8Array(12)), byte => byte.toString(16).padStart(2, '0')).join('')
const offer = (kind, value) => { const id = nonce(); db.offers[id] = { kind, at: now(), ...value }; return id }
const use = (id, kind) => { const found = db.offers[id]; if (!found || found.kind !== kind) fail(409, 'stale', STALE); if (now() - found.at > 300) { delete db.offers[id]; fail(409, 'expired', EXPIRED) } delete db.offers[id]; return found }
const wait = ms => new Promise(done => setTimeout(done, ms * db.speed))
const event = (kind, target, outcome, text, out = null, link = null) => { const entry = { id: 'e' + nonce().slice(0, 6), kind, target, started: now(), ended: now(), outcome, text, left_computer: Boolean(out), out, link }; db.events.unshift(entry); return entry }
const project = id => db.projects.find(item => item.id === id) ?? fail(404, 'not_found', 'This project is not in your library.')
const targetOf = item => ({ kind: 'project', id: item.id, name: item.name })
const topicTarget = topic => ({ kind: 'topic', id: topic, name: topic })
const openIdeas = () => db.ideas.filter(idea => !idea.checks?.[0]?.source && ['active', 'saved'].includes(idea.history[0]?.state ?? 'active'))

// Reading. The next chosen folder is always the fictional Kite, unless a state asks for another one.
const FOLDERS = {
  kite: { name: 'Kite', root: '/home/dana/code/kite', rules: [{ name: '.gitignore', unavailable: false }], sources: [{ name: 'README.md', unavailable: false, size: 3174 }, { name: 'Cargo.toml', unavailable: 'Not in this folder' }, { name: 'package.json', unavailable: false, size: 1229 }, { name: 'pyproject.toml', unavailable: 'Not in this folder' }] },
  rivet: { name: 'Rivet', root: '/home/dana/code/rivet', rules: [{ name: '.gitignore', unavailable: false }], sources: [{ name: 'README.md', unavailable: false, size: 6120 }, { name: 'Cargo.toml', unavailable: 'Not in this folder' }, { name: 'package.json', unavailable: false, size: 1804 }, { name: 'pyproject.toml', unavailable: 'Not in this folder' }] }
}
export const REFUSALS = {
  folder_not_absolute: 'Type the full path. It starts with a slash.', folder_not_found: 'There is no folder at this path.', folder_linked: 'This path goes through a link. Type the real path of the folder.', folder_nested: 'This folder is inside another Git repository. Choose the main project folder.',
  folder_excluded: 'This is a dependency or data folder. Choose the project folder that uses it.', folder_library: 'NeedHound keeps its own library in this folder. Choose another one.', folder_rules: 'NeedHound could not read the ignore rules here, so it cannot tell what to leave out.', folder_changing: 'Files in this folder kept changing for three seconds. Wait until the work there stops, then try again.'
}
const itemsFor = name => data.items[name.toLowerCase()] ?? data.items.kite
const scope = (folder, extra = {}) => { if (db.bare) folder = { ...folder, name: 'Empty', sources: folder.sources.map(one => ({ ...one, unavailable: 'Not in this folder' })) }; return { nonce: offer('folder', { folder }), root: folder.root, rules: folder.rules, sources: folder.sources, project_id: db.projects.find(item => item.root === folder.root)?.id ?? null, ...extra } }
const finishRead = (item, files, folder) => {
  const read = nonce(), all = itemsFor(item.name.split('/').pop()).map(one => ({ ...one, state: one.state === 'new' && (db.sharedFor?.[item.id] ?? []).includes(one.id) ? 'shared' : one.state })).filter(one => files.includes(one.file))
  const used = files.filter(name => all.some(one => one.file === name)), skipped = [...files.filter(name => !used.includes(name)).map(name => `${name}: empty`), ...(folder?.sources ?? []).filter(source => !files.includes(source.name) && !source.unavailable).map(source => `${source.name}: not selected`)]
  if (!used.length || db.unusable) return { project_id: null, recorded: null, snapshot: { used, skipped: ['README.md: has no text', ...skipped.filter(line => !line.startsWith('README'))], facts: [] }, read: null, expires: null, items: [] }
  db.reads[read] = { project: item.id, items: all, expires: now() + 1800 }
  Object.assign(item, { last_read: now(), files: used, state: 'linked', eligible: true })
  item.schedule.scope_changed = false
  return { project_id: item.id, recorded: db.recorded ?? null, snapshot: { used, skipped, facts: used.map(name => `${name}: ${all.filter(one => one.file === name).length} items`) }, read, expires: now() + 1800, items: all }
}
const newProject = fields => { const item = { id: hex(fields.root ?? fields.repository, 16), files: [], state: 'linked', last_read: null, last_result: null, mark: Math.max(-1, ...db.projects.map(one => one.mark)) + 1, schedule: { mode: 'manual', version: 0, pending: false, scope_changed: false, status: null, updated: null }, eligible: true, rules: ['.gitignore'], ...fields }; db.projects.push(item); db.results[item.id] = []; return item }

// Runs
export const PROMPT = 'Use the needhound tools. Call read_context, follow its task, then call submit_result once. Do not use other tools.'
export const starting = agent => ({ link: agent === 'claude' ? `claude-cli://open?q=${encodeURIComponent(PROMPT)}` : null, command: agent === 'other' ? PROMPT : `${agent} '${PROMPT}'` })
export const task = kind => ({ project: 'Suggest one to three features, improvements or technologies for this project. Use only the evidence below. Give the closest existing solution and the gap that remains. If the evidence is not enough, say so.', discover: 'Decide whether these public reports describe the same unmet need. Name the closest existing solution and the gap that remains. If the evidence is not enough, say so.', idea: 'Check this idea. Look for a reason why it is wrong or already solved, and return one note.' })[kind]
const packet = ({ kind, target, question, evidence, extra = {} }) => JSON.stringify({ kind, task: task(kind), ...extra, ...(question && { question }), evidence }, null, 2)
export const later = (ms, step) => { const mine = db; setTimeout(() => { if (mine === db) step() }, ms * db.speed) }
export const agentReads = (client = { claude: 'claude-code', codex: 'codex-mcp-client', other: 'other-client' }[db.run?.agent]) => {
  const run = db.run; if (!run || run.state !== 'waiting') return
  Object.assign(run, { state: 'working', read_at: now(), expires: now() + 900, client: { name: client, version: client === 'claude-code' ? '2.1.354' : client.startsWith('codex') ? '0.179.0' : '1.4.0', matches: true }, asking: null, start: null })
  const agent = db.agents.find(one => one.agent === run.agent); if (agent) agent.seen = { at: now(), name: client, version: run.client.version }
  touch()
}
export const endRun = (state, more = {}) => {
  const run = db.run; if (!run) return
  Object.assign(run, { state, ended: now(), start: null, asking: null, ...more }); db.run = null
  const text = { done: { ideas: `${run.result?.ideas?.length} idea${run.result?.ideas?.length === 1 ? '' : 's'} returned`, candidate: '1 candidate returned', note: '1 note returned' }[run.result?.kind], nothing: 'Not enough evidence', expired: run.read_at ? 'The time ended before a result came' : 'The time ended. Nothing was read', stopped: run.read_at ? 'You stopped it after the text was read' : 'You stopped it. Nothing was read', disconnected: 'The agent closed before it returned a result', interrupted: run.read_at ? 'NeedHound restarted after the text was read' : 'NeedHound restarted. Nothing was read' }[state]
  const entry = event('run', run.target, state, text ?? state, run.read_at ? { left: { claude: 'Claude Code', codex: 'Codex', other: 'Your agent' }[run.agent], bytes: run.bytes } : null, `/runs/${run.id}`); entry.started = run.started
  touch()
}
export const agentReturns = () => {
  const run = db.run; if (!run || run.state !== 'working' || !run.allow_result) return
  if (run.target.kind === 'idea') { const idea = db.ideas.find(one => one.id === run.target.id); idea.notes.unshift({ revision: idea.revision, received: stamp(), source: 'Rivet cache logs, version 4', observation: 'The log prints the full key for each run. It still does not say which part changed, so the gap looks open.' }); return endRun('done', { result: { kind: 'note', idea_id: idea.id } }) }
  if (run.target.kind === 'topic') {
    const topic = db.topics[run.target.id], leads = (topic.complete ?? topic.partial).leads.flat(), picked = run.items.map(id => leads.find(one => one.id === id)), reference = hex(run.id, 24)
    topic.analyses.unshift({ reference, reviewed: { selection: { topic: run.target.id, revision: topic.revision, ids: run.items }, ask_checked: (topic.complete ?? topic.partial).ask.checked, github_checked: (topic.complete ?? topic.partial).github.checked, reports: picked, ...(run.question && { question: run.question }) }, agent: run.agent, received: stamp(), assessment: null, assessed: null, idea_id: null, current: true,
      reply: { kind: 'candidate', ...candidate(run.target.id, picked) } })
    return endRun('done', { result: { kind: 'candidate', topic: run.target.id, reference } })
  }
  const item = project(run.target.id), set = data.answers[item.name.toLowerCase()] ?? data.answers.kite, evidence = run.evidence, made = set.map((row, index) => {
    const [type, title, audience, observation, need_line, proposal, gap, gap_line, tool, does, ids] = row
    const known = ids.map(id => evidence.find(one => one.id === id)).filter(Boolean), cited = known.length ? known : evidence.slice(0, 2)
    return { ...data.projectIdea(run.id + index, item.id, 0, 12, type, audience, { title, observation, need_line, proposal, gap, gap_line }, cited.map(one => ({ id: one.id, heading: one.heading, text: one.text, url: '' })), { id: tool, text: does, url: '' }), recorded_at: stamp(), agent: run.agent, github: item.commit ? { repository_id: item.repository_id, repository: item.repository, commit: item.commit } : null }
  })
  db.ideas.unshift(...made); item.last_result = now(); (db.sharedFor ??= {})[item.id] = run.items
  db.results[item.id].unshift({ reference: hex(run.id, 24), recorded: stamp(), commit: item.commit ?? null, agent: run.agent, ideas: made.map(one => one.id), reason: null })
  endRun('done', { result: { kind: 'ideas', ideas: made.map(one => ({ id: one.id, snapshot: null })) } })
}
const candidate = (topic, reports) => ({ title: topic.includes('webhook') ? 'Preview a retry schedule before the first failure' : `One place to follow ${topic}`, audience: 'Small teams that receive webhooks', need: 'Teams copy events out of logs and send them again by hand, because they cannot see what the next attempt will look like.', need_line: 'Teams replay events from logs by hand', proposal: 'Generate the next attempts for an event, with their timing and headers, and send them to a local handler.', alternative: 'Relaybin', existing_capability: 'It records incoming webhooks and sends them again on request.', gap: 'It replays recorded events only. Nobody can preview an attempt that has not happened yet.', gap_line: 'Replay needs a recorded event', reports: reports.map(one => ({ id: one.id, quote: one.excerpt.split(/(?<=[.])\s/)[1]?.replace(/[.]$/, '') ?? one.excerpt.slice(0, 60) })), comparison: { id: reports.at(-1).id, quote: reports.at(-1).excerpt.split(/(?<=[.])\s/)[1] ?? reports.at(-1).excerpt } })
const simulate = () => { if (!db.auto) return; const run = db.run; later(4500, () => { if (db.run === run) agentReads() }); const back = () => later(9500, () => { if (db.run === run) run.allow_result ? agentReturns() : later(4000, back) }); back() }

// Searching public reports
const leadsOf = topic => (db.topics[topic]?.complete ?? data.topics()['webhook retries'].complete).leads
const collect = async ({ topic, retry, query, ask }) => {
  const known = db.topics[topic], mine = db, pages = { github: query ? null : known.partial.github, ask: ask ? null : known.partial.ask }, errors = {}
  if (!db.topicOrder.includes(topic)) db.topicOrder.unshift(topic)
  const entry = db.topics[topic] = { topic, revision: (known?.revision ?? 0) + 1, unchanged: false, schedule: known?.schedule ?? { mode: 'manual', version: 0 }, analyses: known?.analyses ?? [], partial: retry ? known.partial : null, complete: known?.complete ?? null, stopped: null, interrupted: null, unsaved: null, stage: { github: query ? 'waiting' : 'done', ask: ask ? 'waiting' : 'done' } }
  db.collecting = [topic]; touch()
  for (const key of ['github', 'ask']) {
    if (pages[key]) continue
    entry.stage = { ...entry.stage, [key]: 'checking' }; touch()
    await wait(2200); if (mine !== db || !entry.stage) return
    if (key === 'github' && db.failGithub) { errors.github = 'Unavailable'; db.failGithub = false }
    const checked = new Date(now() * 1000).toISOString().slice(0, 19) + 'Z', found = data.page(checked, leadsOf(topic), errors)
    pages[key] = found[key]
    const sources = Object.keys(pages).filter(name => pages[name]), old = Object.fromEntries(sources.filter(name => pages[name].error).map(name => [name, pages[name].error]))
    entry.partial = { ...pages, leads: data.page(checked, leadsOf(topic), old, sources).leads }; entry.revision++
    entry.stage = { ...entry.stage, [key]: pages[key].error ? 'failed' : 'done' }; touch()
  }
  const bad = ['github', 'ask'].filter(key => pages[key].error)
  if (!bad.length) Object.assign(entry, { complete: entry.partial, partial: null })
  entry.stage = null; db.collecting = []
  event('search', topicTarget(topic), bad.length ? 'partial' : 'done', bad.length ? 'GitHub failed. Ask HN finished' : 'GitHub and Ask HN finished', { left: [query && 'GitHub', ask && 'hn.algolia.com'].filter(Boolean).join(' and '), what: `The words “${topic}”` }, `/discover/${encodeURIComponent(topic)}`)
  touch()
}

const routes = []
const on = (method, pattern, handler) => routes.push([method, new RegExp('^' + pattern.replace(/\{(\w+)\}/g, '(?<$1>[^/]+)') + '$'), handler])
on('GET', '/state', () => ({ version: db.version, now: now(), app: '0.1.0', system: 'linux', port: db.port, counts: { home: openIdeas().length, updates: db.pending.length, pending: targets().filter(one => one.schedule.pending).length, projects: db.projects.length }, runner: db.runner, run: db.run, last_run: db.runs[0]?.ended ? db.runs[0] : null, collecting: db.collecting, settings: db.settings, welcome: db.welcome && !db.projects.length && !db.topicOrder.length && !db.ideas.length }))
on('PUT', '/settings', (_, body) => { if ('welcome' in body) db.welcome = body.welcome; else { if (body.sharing_blocked && db.run) fail(423, 'run_open', 'Stop the open run first.'); Object.assign(db.settings, body) } touch(); return db.settings })
on('POST', '/quit', () => { db.dead = true; return null })
on('GET', '/library', () => ({ projects: db.projects.map(({ id, name, source, mark }) => ({ id, name, github: source === 'github', mark })), ideas: db.ideas, pending: db.pending }))
on('PUT', '/library/{id}', ({ id }, body) => {
  const idea = db.ideas.find(one => one.id === id) ?? fail(404, 'not_found', 'This idea is not in your library.')
  if ((idea.history[0]?.version ?? 0) !== body.version || idea.revision !== body.revision) fail(409, 'stale', STALE)
  const state = { save: 'saved', unsave: 'active', dismiss: 'dismissed', implement: 'implemented', restore: 'active', undo: idea.history[1]?.state ?? 'active' }[body.action]
  idea.history.unshift({ version: body.version + 1, state, decided_at: stamp() }); touch(); return null
})
on('POST', '/library/check-gap', (_, body) => {
  const idea = db.ideas.find(one => one.id === body.target.idea_id)
  if ((idea.checks[0]?.version ?? 0) !== body.version || (idea.history[0]?.version ?? 0) !== body.target.decision_version) fail(409, 'stale', STALE)
  idea.checks.unshift({ version: body.version + 1, revision: idea.revision, checked: stamp(), source: body.source }); touch(); return null
})
on('PUT', '/library/review/{snapshot}', ({ snapshot }, body) => {
  const place = db.pending.findIndex(one => one.snapshot === snapshot); if (place < 0) fail(409, 'stale', STALE)
  const raw = db.pending[place], { target } = body, idea = target && db.ideas.find(one => one.id === target.idea_id)
  if (target && (!idea || idea.revision !== target.revision || (idea.project_id ?? null) !== target.project_id || (idea.history[0]?.version ?? 0) !== target.decision_version || (idea.checks[0]?.version ?? 0) !== body.gap_version)) fail(409, 'stale', STALE)
  if (body.action === 'compare') return { revision: 0, date: raw.recorded_at, can_advance: !raw.repeated, changes: changesOf(idea, raw) }
  db.pending.splice(place, 1)
  if (body.action === 'separate') { const id = hex(snapshot, 32); db.ideas.unshift({ id, revision: 1, recorded_at: raw.recorded_at, project_id: raw.project_id, github: raw.github, recommendation: raw.recommendation, analysis: raw.analysis, history: [], checks: [], notes: [], agent: 'claude' }); touch(); return { id } }
  if (body.advance) { idea.updates = [{ revision: idea.revision + 1, date: stamp(), can_advance: true, changes: changesOf(idea, raw) }, ...(idea.updates ?? [])]; idea.revision++; if (raw.analysis) idea.analysis = raw.analysis; else idea.recommendation = raw.recommendation }
  else idea.linked = [...(idea.linked ?? []), hex(snapshot, 32)]
  touch(); return { id: idea.id }
})
const plainOf = ({ recommendation, analysis }) => recommendation ? { texts: { Title: recommendation.summary.title, Proposal: recommendation.summary.proposal, Gap: recommendation.summary.gap }, reports: recommendation.reports } : { texts: { Title: analysis.reply.title, Proposal: analysis.reply.proposal, Gap: analysis.reply.gap }, reports: analysis.reviewed.reports.map(one => ({ id: one.id, text: one.excerpt })) }
// As the real server does, this lists only what differs.
const changesOf = (idea, raw) => {
  const before = plainOf(idea), after = plainOf(raw), had = text => before.reports.some(one => one.text === text)
  return [...after.reports.filter(one => before.reports.find(old => old.id === one.id)?.text !== one.text).map(one => ({ id: one.id, before: before.reports.find(old => old.id === one.id)?.text ?? null, after: one.text, repeated: had(one.text) })),
    ...before.reports.filter(old => !after.reports.some(one => one.id === old.id)).map(old => ({ id: old.id, before: old.text })),
    ...Object.keys(after.texts).filter(name => before.texts[name] !== after.texts[name]).map(name => ({ id: name, before: before.texts[name], after: after.texts[name], repeated: false }))]
}
on('GET', '/projects', () => db.projects.map(item => ({ ...item, ideas: openIdeas().filter(idea => idea.project_id === item.id).length })))
on('GET', '/projects/{id}/results', ({ id }) => { project(id); return db.results[id] ?? [] })
on('GET', '/projects/{id}/results/{reference}', ({ id, reference }) => (db.results[id] ?? []).find(one => one.reference === reference) ?? fail(404, 'not_found', 'This result is not in your library.'))
on('PUT', '/projects/{id}/read', ({ id }) => {
  const item = project(id); if (item.schedule.pending) fail(423, 'pending_review', 'A scheduled read is waiting. Review it first.')
  if (item.source === 'github') return { repository: item.repository, nonce: offer('github', { repository: item.repository }) }
  if (item.state === 'not_found') fail(422, 'folder_not_found', REFUSALS.folder_not_found)
  return scope(FOLDERS[item.name.toLowerCase()] ?? { ...FOLDERS.rivet, root: item.root, sources: ['README.md', 'Cargo.toml', 'package.json', 'pyproject.toml'].map(name => ({ name, unavailable: item.files.includes(name) ? false : 'Not in this folder', size: 2048 })) }, { files: item.files })
})
on('PUT', '/projects/{id}/locate', async ({ id }, body) => { const item = project(id); if (!body.path) await wait(900); const path = body.path ?? db.locate?.new ?? '/home/dana/archive/' + item.name.toLowerCase(); refuse(path); const other = db.projects.find(one => one.root === path && one.id !== id); return { nonce: offer('locate', { id, path }), old: item.root, new: path, same: db.locate?.same ?? true, other_project: db.locate?.other ?? other?.name ?? null } })
on('POST', '/projects/{id}/locate', ({ id }, body) => { const found = use(body.nonce, 'locate'), item = project(id); Object.assign(item, { root: found.path, state: 'linked' }); Object.assign(item.schedule, { mode: 'manual', hours: null }); touch(); return null })
on('DELETE', '/projects/{id}/locate', (_, body) => { use(body.nonce, 'locate'); return null })
on('POST', '/projects/{id}/disconnect', ({ id }) => { const item = project(id); item.state = 'disconnected'; item.eligible = false; Object.assign(item.schedule, { mode: 'manual', hours: null, pending: false }); if (db.run?.target.id === id) endRun('stopped'); event('project', targetOf(item), 'done', 'You disconnected it. Ideas and history stay', null, `/projects/${id}`); touch(); return null })
on('PUT', '/removal', (_, { kind, target }) => {
  const ideas = db.ideas.filter(idea => kind === 'everything' || (kind === 'project' ? idea.project_id === target : false)), state = name => ideas.filter(idea => idea.history[0]?.state === name).length
  const results = kind === 'project' ? db.results[target].length : kind === 'topic' ? db.topics[target].analyses.length : Object.values(db.results).flat().length + Object.values(db.topics).flatMap(one => one.analyses).length
  const item = kind === 'project' ? project(target) : null, stops = [db.run && (kind === 'everything' || db.run.target.id === target) && 'run', (item?.schedule.mode === 'review_first' || (kind === 'topic' && db.topics[target].schedule.mode === 'review_first') || (kind === 'everything' && targets().some(one => one.schedule.mode === 'review_first'))) && 'schedule', kind === 'everything' && db.runner.active && 'runner'].filter(Boolean)
  const counts = { ideas: ideas.length, saved: state('saved'), dismissed: state('dismissed'), implemented: state('implemented'), results, runs: db.events.filter(one => one.kind === 'run' && (kind === 'everything' || one.target.id === target)).length, ...(kind === 'topic' && { reports: (db.topics[target].complete ?? db.topics[target].partial)?.leads.flat().length ?? 0 }), ...(kind === 'everything' && { projects: db.projects.length, topics: db.topicOrder.length }) }
  return { nonce: offer('removal', { kind: 'removal', what: kind, target }), name: item?.name ?? target ?? 'All local data', counts, stops }
})
on('POST', '/removal', async (_, body) => {
  const found = use(body.nonce, 'removal'); await wait(900)
  if (found.what === 'everything') { if (body.confirm !== 'delete') fail(422, 'invalid', 'Type delete to continue.', 'confirm'); Object.assign(db, { projects: [], ideas: [], pending: [], topics: {}, topicOrder: [], results: {}, runs: [], run: null, events: [], runner: { active: false, failure: null }, settings: { theme: 'system', sharing_blocked: false }, welcome: true, reads: {}, sharedFor: {} }); touch(); return null }
  if (db.run?.target.id === found.target) endRun('stopped')
  if (found.what === 'project') { db.projects = db.projects.filter(one => one.id !== found.target); db.ideas = db.ideas.filter(one => one.project_id !== found.target); delete db.results[found.target] }
  else { delete db.topics[found.target]; db.topicOrder = db.topicOrder.filter(one => one !== found.target) }
  db.events = db.events.filter(one => one.target.id !== found.target); touch(); return null
})
on('DELETE', '/removal', (_, body) => { use(body.nonce, 'removal'); return null })

const refuse = path => {
  const code = !path.startsWith('/') ? 'folder_not_absolute' : path.includes('node_modules') ? 'folder_excluded' : path.includes('.needhound') ? 'folder_library' : path.includes('/link') ? 'folder_linked' : path.includes('/inner') ? 'folder_nested' : path.includes('/busy') ? 'folder_changing' : path.includes('/rules') ? 'folder_rules' : /\/(missing|nothing)/.test(path) ? 'folder_not_found' : null
  if (code) fail(422, code, REFUSALS[code], 'path')
}
on('PUT', '/folder', async (_, body) => {
  if (body.path) { refuse(body.path); await wait(500); const name = body.path.split('/').filter(Boolean).pop() ?? 'root', known = Object.values(FOLDERS).find(one => one.root === body.path); return scope(known ?? { ...FOLDERS.kite, name: name[0].toUpperCase() + name.slice(1), root: body.path }, known && { files: db.projects.find(one => one.root === known.root)?.files }) }
  if (db.dialogOpen) fail(423, 'dialog_open', 'Another folder window is already open. Finish there first.')
  if (!db.folders.dialog) fail(503, 'no_dialog', 'This computer has no folder window that NeedHound can open.')
  db.dialogOpen = true; await wait(1800); db.dialogOpen = false
  if (db.folders.next === null) return null
  const folder = FOLDERS[db.folders.next], known = db.projects.find(one => one.root === folder.root)
  return scope(folder, known && { files: known.files })
})
on('POST', '/folder', async (_, body) => {
  const { folder } = use(body.nonce, 'folder'); await wait(500)
  const known = db.projects.find(one => one.root === folder.root)
  if (known?.schedule.pending) fail(423, 'pending_review', 'A scheduled read is waiting. Review it first.')
  const item = known ?? newProject({ name: folder.name ?? folder.root.split('/').pop(), source: 'folder', root: folder.root }), answer = finishRead(item, body.files, folder)
  if (!answer.project_id && !known) db.projects = db.projects.filter(one => one !== item)
  else event('read', targetOf(item), 'done', `${answer.snapshot.used.join(' and ')}, ${answer.items.length} items found`, null, `/projects/${item.id}`)
  touch(); return answer
})
on('DELETE', '/folder', (_, body) => { delete db.offers[body.nonce]; return null })
on('PUT', '/public/github', (_, body) => {
  const name = body.repository.trim().replace(/^https:\/\/github\.com\//, '').replace(/\/$/, '')
  if (!/^[A-Za-z0-9][A-Za-z0-9-]{0,38}\/[A-Za-z0-9._-]{1,100}$/.test(name)) fail(422, 'invalid', 'Use owner/name or a GitHub link to the repository page.', 'repository')
  return { repository: name, nonce: offer('github', { repository: name }) }
})
const GITHUB = { missing: [404, 'repository_not_public', 'GitHub did not find a public repository with this name. It may be private, renamed or misspelled. GitHub does not say which.'], limit: [429, 'github_limit', 'GitHub accepts only a few requests an hour without sign-in. Try again after 15:05.'], offline: [502, 'github_unavailable', 'GitHub did not answer. Check your internet connection, then try again.'], odd: [502, 'github_invalid', 'GitHub sent an answer that NeedHound cannot use, or the branch name has characters it does not accept.'] }
on('POST', '/public/github', async (_, body) => {
  use(body.nonce, 'github'); await wait(1500)
  const trouble = GITHUB[body.repository.split('/')[1]]; if (trouble) fail(...trouble)
  const commit = hex(body.repository + 'c', 40), known = db.projects.find(one => one.repository === body.repository)
  const sources = [{ name: 'README.md', unavailable: null, size: 5210 }, { name: 'Cargo.toml', unavailable: null, size: 890 }, { name: 'package.json', unavailable: 'Not in this repository', size: null }, { name: 'pyproject.toml', unavailable: 'Not in this repository', size: null }].map(one => db.bareRepo ? { ...one, unavailable: 'Not in this repository', size: null } : one)
  return { nonce: offer('scope', { repository: body.repository, commit, sources }), github: { repository_id: known?.repository_id ?? '5' + parseInt(hex(body.repository, 7), 16), repository: db.renamed ?? body.repository, commit }, branch: 'main', sources, project_id: known?.id ?? null, files: known?.files ?? null, renamed: db.renamed ? body.repository : null }
})
on('POST', '/public/github/files', async (_, body) => {
  const found = use(body.nonce, 'scope'); await wait(900)
  if (db.downloadFails) fail(502, 'github_unavailable', 'README.md did not finish downloading.')
  const known = db.projects.find(one => one.repository === body.repository), item = known ?? newProject({ name: body.repository, source: 'github', repository: body.repository, repository_id: '5' + parseInt(hex(body.repository, 7), 16), branch: 'main' })
  item.commit = body.commit
  const all = body.files.flatMap(file => file === 'README.md' ? data.items.rivet.filter(one => one.file === file).map(one => ({ ...one, state: 'new' })) : [{ id: 'Cargo.toml#dependencies', file, heading: 'Dependencies', text: 'axum 0.8, rusqlite 0.37, tokio 1.48', state: 'new' }]), read = nonce()
  db.reads[read] = { project: item.id, items: all, expires: now() + 1800 }; Object.assign(item, { last_read: now(), files: body.files, state: 'linked', eligible: true })
  event('read', targetOf(item), 'done', `${body.files.join(' and ')} at commit ${body.commit.slice(0, 7)}`, { left: 'GitHub', what: 'The repository name' }, `/projects/${item.id}`); touch()
  return { project_id: item.id, recorded: null, snapshot: { used: body.files, skipped: found.sources.filter(one => !one.unavailable && !body.files.includes(one.name)).map(one => `${one.name}: not selected`), facts: [] }, read, expires: now() + 1800, items: all }
})
on('DELETE', '/public/github', (_, body) => { delete db.offers[body.nonce]; return null })
on('GET', '/reads/{read}', ({ read }) => { const found = db.reads[read]; if (!found || found.expires < now()) fail(409, 'expired', 'This text is no longer in memory. Read the files again.'); return { ...found, name: project(found.project).name } })

const needs = page => !page || Boolean(page.error)
on('GET', '/public/discover', () => db.topicOrder.map(name => { const topic = db.topics[name], done = topic.partial && ['github', 'ask'].some(key => !needs(topic.partial[key])), last = done || !topic.complete ? topic.partial : topic.complete; return { topic: name, checked: (last?.github ?? last?.ask)?.checked ?? null, leads: last?.leads.length ?? 0, analyses: topic.analyses.length, partial: Boolean(topic.partial), failed: [['github', 'GitHub'], ['ask', 'Ask HN']].filter(([key]) => topic.partial?.[key]?.error).map(([, name]) => name), unfinished: Boolean(topic.stopped || topic.interrupted), scheduled: topic.schedule.mode === 'review_first', pending: Boolean(topic.schedule.pending) } }))
on('PUT', '/public/discover', (_, { topic, retry }) => {
  if (!/^[A-Za-z0-9 -]{1,64}$/.test(topic) || !topic.trim()) fail(422, 'invalid', 'Use up to 64 English letters, digits, spaces and hyphens.', 'topic')
  const name = topic.trim().toLowerCase().replace(/\s+/g, ' '), known = db.topics[name]
  if (known?.schedule.pending) fail(423, 'pending_review', 'Scheduled reports for this topic are waiting. Review them first.')
  return { nonce: offer('search', { topic: name }), plan: { topic: name, revision: known?.revision ?? 0, retry: Boolean(retry), ask: retry && !needs(known?.partial?.ask) ? null : name, query: retry && !needs(known?.partial?.github) ? null : `"${name}" is:issue is:open is:public in:title,body` } }
})
on('POST', '/public/discover', async (_, body) => { use(body.nonce, 'search'); await collect(body.plan); return null })
on('DELETE', '/public/discover', (_, body) => { delete db.offers[body.nonce]; return null })
on('GET', '/public/discover/{topic}', ({ topic }) => db.topics[topic] ?? fail(404, 'not_found', 'This topic is not in your library.'))
on('POST', '/public/discover/{topic}/stop', ({ topic }) => { const entry = db.topics[topic]; db.collecting = []; if (!entry.stage) return null; entry.stopped = { github: !needs(entry.partial?.github), ask: !needs(entry.partial?.ask) }; entry.stage = null; event('search', topicTarget(topic), 'stopped', 'You stopped it. Finished sources are kept', { left: 'GitHub', what: `The words “${topic}”` }, `/discover/${encodeURIComponent(topic)}`); touch(); return null })
on('PUT', '/public/discover/{topic}/{reference}/check', ({ topic, reference }, body) => {
  const entry = db.topics[topic], found = entry?.analyses.find(one => one.reference === reference) ?? fail(404, 'not_found', 'This analysis is not in your library.')
  if (entry.revision !== body.revision || found.assessment) fail(409, 'stale', STALE)
  Object.assign(found, { assessment: body.assessment, assessed: stamp() }); touch()
  event('check', topicTarget(topic), 'done', body.assessment.kind === 'supported' ? 'You confirmed the gap. It became an idea' : body.assessment.kind === 'solved' ? 'You found that it is already solved' : 'You found too little evidence', null, `/discover/${encodeURIComponent(topic)}/${reference}`)
  if (body.assessment.kind !== 'supported') return { id: null, snapshot: null }
  if (db.similar) { db.pending.unshift({ snapshot: hex(reference, 24), recorded_at: stamp(), analysis: found }); return { id: null, snapshot: hex(reference, 24) } }
  found.idea_id = hex(reference, 32); db.ideas.unshift({ id: found.idea_id, revision: 1, recorded_at: stamp(), history: [], checks: [], notes: [], agent: found.agent, analysis: found }); touch(); return { id: found.idea_id, snapshot: null }
})

const targets = () => [...db.topicOrder.map(name => ({ kind: 'discover', target: name, name, source: 'discover', eligible: Boolean(db.topics[name].complete), schedule: { version: 0, pending: false, scope_changed: false, status: null, updated: null, ...db.topics[name].schedule } })), ...db.projects.map(item => ({ kind: 'project', target: item.id, name: item.name, source: item.source, eligible: item.eligible && item.state === 'linked' && !item.schedule.pending, files: item.eligible ? item.files : null, mark: item.mark, root: item.root, state: item.state, schedule: item.schedule }))]
const scheduleOf = (kind, target) => kind === 'project' ? project(target).schedule : (db.topics[target] ?? fail(404, 'not_found', 'This topic is not in your library.')).schedule
on('GET', '/public/schedule', () => ({ now: now(), runner: db.runner, targets: targets() }))
on('PUT', '/public/schedule/runner', (_, body) => { db.runner = body.active ? { active: true, started: now(), failure: null } : { active: false }; touch(); return db.runner })
on('PUT', '/public/schedule/review', (_, { kind, target, version, hours }) => {
  const schedule = scheduleOf(kind, target), item = kind === 'project' ? project(target) : null
  if ((schedule.version ?? 0) !== version || ![6, 24, 168].includes(hours)) fail(409, 'stale', STALE)
  if (item && !item.eligible) fail(423, 'busy', 'Read this project once first.')
  const first = now() + hours * 3600
  return { kind, target, nonce: offer('schedule', { target, hours }), consent: { version, hours, first, ...(item ? { project: { id: target, revision: 1, scope: { files: item.files, source: item.source === 'github' ? { kind: 'git_hub', repository: item.repository, repository_id: item.repository_id, branch: item.branch } : { kind: 'folder', root: item.root, rules: item.rules.map(name => ({ name })) } } } } : { scope: { query: `"${target}" is:issue is:open is:public in:title,body`, words: target } }) } }
})
on('POST', '/public/schedule/review', (_, { kind, target, nonce: id }) => { const found = use(id, 'schedule'), schedule = scheduleOf(kind, target); Object.assign(schedule, { mode: 'review_first', hours: found.hours, due: now() + found.hours * 3600, version: (schedule.version ?? 0) + 1, status: null, scope_changed: false }); touch(); return null })
on('DELETE', '/public/schedule/review', (_, body) => { delete db.offers[body.nonce]; return null })
on('POST', '/public/schedule/stop', (_, { kind, target }) => { const schedule = scheduleOf(kind, target); Object.assign(schedule, { mode: 'manual', hours: null, due: null, version: (schedule.version ?? 0) + 1, status: 'Stopped', updated: now() }); touch(); return null })
on('PUT', '/public/schedule/pending', (_, { kind, target }) => {
  const schedule = scheduleOf(kind, target); if (!schedule.pending) fail(409, 'nothing_new', 'Nothing is waiting here any more.')
  const id = offer('pending', { target }), base = { kind, target, nonce: id, version: schedule.version, updated: schedule.updated }
  if (kind === 'project') { const item = project(target); return { ...base, changed: schedule.old ? undefined : 3, view: { files: item.files, facts: schedule.old ? ['README.md: word count 1,204. Mentions: cache, CI.', 'package.json: 4 dependencies, 4 scripts.'] : [], root: item.root ?? null, repository: item.repository ?? null, commit: item.commit ?? null } } }
  const { leads } = db.topics[target].complete, from = kind => ({ checked: schedule.updated, error: null, count: leads.flat().filter(one => one.id.startsWith(kind)).length })
  return { ...base, view: { ask: from('ask'), github: from('github'), leads, new: leads.slice(2, 5).flat().map(one => one.id) } }
})
on('POST', '/public/schedule/pending', (_, { kind, target, nonce: id, keep }) => { use(id, 'pending'); const schedule = scheduleOf(kind, target); Object.assign(schedule, { pending: false, status: keep ? 'Opened for review' : 'Discarded', updated: now(), version: schedule.version + 1 }); if (kind === 'project') project(target).eligible = !keep || project(target).eligible; event(kind === 'project' ? 'read' : 'search', kind === 'project' ? targetOf(project(target)) : topicTarget(target), 'done', keep ? 'You kept the scheduled result' : 'You discarded the scheduled result'); touch(); return keep ? { project_id: target, recorded: null, snapshot: { used: [], skipped: [], facts: [] }, github: null } : null })
on('DELETE', '/public/schedule/pending', (_, body) => { delete db.offers[body.nonce]; return null })

on('GET', '/agents', () => db.agents.map(agent => ({ ...agent, commands: commands(agent) })))
const PROGRAM = '/home/dana/.local/bin/needhound', SERVER = `${PROGRAM} mcp`
const commands = ({ agent }) => agent === 'claude' ? { add: 'claude mcp add --scope user needhound -- /home/dana/.local/bin/needhound mcp', remove: 'claude mcp remove --scope user needhound', server: SERVER, program: PROGRAM } : { add: 'codex mcp add needhound -- /home/dana/.local/bin/needhound mcp', remove: 'codex mcp remove needhound', server: SERVER, program: PROGRAM }
on('POST', '/agents/check', async () => { await wait(1400); for (const agent of db.agents) { if (agent.found === null) Object.assign(agent, db.found?.[agent.agent] ?? { found: true, version: agent.agent === 'claude' ? '2.1.354' : '0.179.0', signed_in: true, method: 'account', added: false, command_matches: null }); agent.checked = now() } touch(); return db.agents.map(agent => ({ ...agent, commands: commands(agent) })) })
on('POST', '/agents/{name}/add', async ({ name }) => { await wait(700); const agent = db.agents.find(one => one.agent === name); if (db.addFails) fail(422, 'invalid', 'claude: error: unknown option \'--scope\'. Did you mean --server?'); Object.assign(agent, { added: true, command_matches: true }); touch(); return db.agents.map(one => ({ ...one, commands: commands(one) })) })
on('POST', '/agents/{name}/remove', async ({ name }) => { await wait(500); Object.assign(db.agents.find(one => one.agent === name), { added: false, command_matches: null, seen: null }); touch(); return db.agents.map(one => ({ ...one, commands: commands(one) })) })

on('PUT', '/runs', (_, { target, question }) => {
  if (db.settings.sharing_blocked) fail(423, 'sharing_blocked', 'Sharing is turned off in Settings.')
  if (new TextEncoder().encode(question ?? '').length > 1000) fail(413, 'too_large', 'Shorten the question to 1,000 bytes.', 'question')
  let body, items, name, id
  if (target.kind === 'project') {
    const read = db.reads[target.read]; if (!read || read.expires < now()) fail(409, 'expired', 'This text is no longer in memory. Read the files again.')
    const evidence = target.items.map(key => read.items.find(one => one.id === key)); items = target.items; id = read.project; name = project(id).name
    body = { text: packet({ kind: 'project', question, evidence: evidence.map(({ id, text }) => ({ id, text })) }), evidence }
  } else if (target.kind === 'discover') {
    const topic = db.topics[target.topic]; if (topic.revision !== target.revision) fail(409, 'stale', STALE)
    const reports = target.ids.map(key => (topic.complete ?? topic.partial).leads.flat().find(one => one.id === key)); items = target.ids; id = name = target.topic
    body = { text: packet({ kind: 'discover', question, extra: { topic: name }, evidence: reports.map(({ id, title, published, excerpt }) => ({ id, title, published, text: excerpt })) }), evidence: reports }
  } else {
    const idea = db.ideas.find(one => one.id === target.idea_id) ?? fail(404, 'not_found', 'This idea is not in your library.'), record = idea.recommendation ?? idea.analysis.reply; id = idea.id; name = (record.summary ?? record).title; items = [idea.id]
    body = { text: packet({ kind: 'idea', question, evidence: [{ id: idea.id.slice(0, 12), revision: idea.revision, ...(record.summary ?? { title: record.title, need: record.need, proposal: record.proposal, gap: record.gap }) }] }), evidence: [] }
  }
  const bytes = new TextEncoder().encode(body.text).length; if (bytes > 16384 + 1400) fail(413, 'too_large', 'This is more than 16 KiB. Select fewer items.')
  const previous = db.previous ?? (target.kind === 'discover' ? db.topics[target.topic].analyses.find(one => String(one.reviewed.selection.ids) === String(target.ids)) : null)
  return { nonce: offer('run', { target: { kind: target.kind === 'discover' ? 'topic' : target.kind, id, name }, ...body, items, bytes, asked: question || null }), text: body.text, bytes, items, previous: previous ? { reference: previous.reference, link: previous.link ?? `/discover/${encodeURIComponent(target.topic)}/${previous.reference}`, recorded: previous.received ?? previous.recorded } : null }
})
on('POST', '/runs', (_, body) => {
  if (db.settings.sharing_blocked) fail(423, 'sharing_blocked', 'Sharing is turned off in Settings.')
  if (db.run) fail(409, 'run_open', 'Another run is open.')
  const found = use(body.nonce, 'run'), run = { id: nonce().slice(0, 16), target: found.target, agent: body.agent, allow_result: body.allow_result, state: 'waiting', started: now(), expires: now() + 600, read_at: null, ended: null, client: null, asking: null, bytes: found.bytes, items: found.items, evidence: found.evidence, question: found.asked, refused: null, result: null, start: starting(body.agent), text: found.text }
  db.run = run; db.runs.unshift(run); touch(); simulate(); return run
})
on('DELETE', '/runs', (_, body) => { delete db.offers[body.nonce]; return null })
on('GET', '/runs/{id}', ({ id }) => db.runs.find(one => one.id === id) ?? oldRun(id) ?? fail(404, 'not_found', 'This run is not in your library.'))
const oldRun = id => { const entry = db.events.find(one => one.link === `/runs/${id}`); if (!entry) return null; const items = db.projects.find(one => one.id === entry.target.id) ? ['README.md#4', 'README.md#7'] : ['ask:41830022', 'github:relaybin/relaybin#67']; return { id, target: entry.target, agent: entry.out?.left === 'Codex' ? 'codex' : 'claude', allow_result: true, state: entry.outcome, started: entry.started, read_at: entry.out ? entry.started + 45 : null, ended: entry.ended, client: { name: entry.out?.left === 'Codex' ? 'codex-mcp-client' : 'claude-code', version: entry.out?.left === 'Codex' ? '0.179.0' : '2.1.354', matches: true }, bytes: entry.out?.bytes ?? 1284, items, old: true, result: entry.outcome === 'nothing' ? { kind: 'insufficient_evidence', reason: 'The two selected items only name the dependencies and scripts. They do not describe a problem that someone has.' } : entry.target.kind === 'project' ? { kind: 'ideas', ideas: db.ideas.filter(idea => idea.project_id === entry.target.id).slice(0, 1).map(idea => ({ id: idea.id })) } : { kind: 'candidate', topic: entry.target.id, reference: db.topics[entry.target.id]?.analyses[0]?.reference } } }
on('PUT', '/runs/{id}', ({ id }, body) => { const run = db.run; if (!run || run.id !== id) fail(409, 'stale', STALE); if (body.allow_result) run.allow_result = true; if (body.client === 'allow') agentReads(run.asking.name); if (body.client === 'refuse') run.asking = null; touch(); return run })
on('POST', '/runs/{id}/stop', ({ id }) => { const run = db.run; if (!run || run.id !== id) fail(409, 'stale', STALE); endRun('stopped'); return run })
on('GET', '/activity', (_, __, query) => { const target = query.get('target'), before = Number(query.get('before')) || 0, all = db.events.filter(one => !target || one.target.id === target); const sum = one => { const mine = db.events.filter(two => two.target.id === one.id), short = two => two ? { at: two.ended ?? two.started, text: two.text } : null; return { ...one, attempt: short(mine[0]), complete: short(mine.find(two => ['done', 'nothing'].includes(two.outcome))) } }; return { targets: [...db.projects.map(item => ({ ...targetOf(item), mark: item.mark })), ...db.topicOrder.map(topicTarget)].map(sum), events: all.slice(before, before + 30), more: all.length > before + 30 ? before + 30 : null } })
on('GET', '/data', () => ({ path: '~/.needhound', bytes: db.projects.length || db.topicOrder.length ? 418_304 : 45_056, counts: { projects: db.projects.length, topics: db.topicOrder.length, ideas: db.ideas.length, runs: db.events.filter(one => one.kind === 'run').length } }))
on('GET', '/example', () => ({ id: 'example', example: true, revision: 1, recorded_at: data.sql(0, 9), history: [], checks: [], notes: [], agent: null, project_id: null, github: null, recommendation: { summary: { title: 'Explain build cache misses between CI runs', observation: 'Two teams had to investigate unexpected rebuilds without a list of changed cache inputs.', need_line: 'Two teams compared cache runs by hand', proposal: 'A small command could compare two jobs and show CI maintainers which files or tool versions changed the cache key.', gap: 'KeyWatch shows the final key, but cannot compare the inputs behind two keys.', gap_line: 'Two keys cannot be compared' }, type: 'improvement', audience: 'CI maintainers', reports: [{ id: 'orchard/site#17', heading: 'Full rebuild after a README edit', url: 'https://github.example/orchard/site/issues/17', text: 'Our CI rebuilt the whole site after a README edit. We had to compare both runs by hand to find which file changed the cache key.' }, { id: 'harbor/worker#42', heading: 'Cache lost after a runner upgrade', url: 'https://github.example/harbor/worker/issues/42', text: 'A runner upgrade invalidated our build cache. The logs only show a new key. Which tool version changed between jobs?' }], alternative: { id: 'KeyWatch inspect', text: 'It shows the cache key and hit or miss for one job. It does not store the files or tool versions used to compute that key.', url: 'https://keywatch.example/docs/inspect' } } }))

// The browser's fetch, for /api only.
const json = (status, body) => new Response(body == null ? (status === 204 ? null : 'null') : JSON.stringify(body), { status })
export const install = () => {
  const real = globalThis.fetch.bind(globalThis)
  globalThis.fetch = async (url, options = {}) => {
    if (!String(url).startsWith('/api')) return real(url, options)
    const address = new URL(url, 'http://needhound'), path = decodeURI(address.pathname.slice(4)), method = options.method ?? 'GET'
    await new Promise(done => setTimeout(done, db.pause ?? 12))
    if (db.dead) throw new TypeError('Failed to fetch')
    if (db.restarted) return json(403, { error: { code: 'session', message: 'NeedHound restarted.' } })
    const fault = db.faults.find(one => one.times !== 0 && (!one.method || one.method === method) && one.path.test(path))
    if (fault) { if (fault.times) fault.times--; if (fault.hang) return new Promise(() => {}); if (fault.dead) { db.dead = true; throw new TypeError('Failed to fetch') } if (fault.restart) { db.restarted = true; return json(403, {}) } fault.before?.(); if (fault.code) return json(fault.status, { error: { code: fault.code, message: fault.message, field: fault.field } }) }
    for (const [verb, pattern, handler] of routes) {
      const found = verb === method && pattern.exec(path); if (!found) continue
      try { const params = Object.fromEntries(Object.entries(found.groups ?? {}).map(([key, value]) => [key, decodeURIComponent(value)])); return json(200, structuredClone(await handler(params, options.body ? JSON.parse(options.body) : {}, address.searchParams))) }
      catch (error) { if (error instanceof Fail) return json(error.status, { error: { code: error.code, message: error.message, field: error.field } }); console.error(error); return json(500, { error: { code: 'local', message: 'The mock server failed.' } }) }
    }
    return json(404, { error: { code: 'not_found', message: `No mock for ${method} ${path}` } })
  }
}
