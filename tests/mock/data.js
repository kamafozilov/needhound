// Fictional data. Every name, report, link, hash and person here is invented.
export const BASE = new Date(2026, 11, 22, 14, 20).getTime() / 1000
export const at = (days, hour = 12, minute = 0) => { const d = new Date(2026, 11, 22 + days, hour, minute); return d.getTime() / 1000 }
export const sql = (days, hour, minute) => new Date(at(days, hour, minute) * 1000).toISOString().slice(0, 19).replace('T', ' ')
export const rfc = (days, hour, minute) => new Date(at(days, hour, minute) * 1000).toISOString().slice(0, 19) + 'Z'
const hex = (seed, length) => { let n = 2166136261; let out = ''; for (let i = 0; out.length < length; i++) { for (const c of seed + i) n = Math.imul(n ^ c.charCodeAt(0), 16777619) >>> 0; out += n.toString(16).padStart(8, '0') } return out.slice(0, length) }
export { hex }

export const projects = () => [
  { id: hex('rivet', 16), name: 'Rivet', source: 'folder', root: '/home/dana/code/rivet', files: ['README.md', 'package.json'], rules: ['.gitignore'], state: 'linked', last_read: at(0, 11, 40), last_result: at(0, 12, 4), mark: 0 },
  { id: hex('tide', 16), name: 'harborlight/tide', source: 'github', repository: 'harborlight/tide', repository_id: '481920377', branch: 'main', commit: hex('tide-c', 40), files: ['README.md', 'Cargo.toml'], state: 'linked', last_read: at(-1, 9, 12), last_result: at(-1, 9, 31), mark: 1 },
  { id: hex('folio', 16), name: 'Folio', source: 'folder', root: '/home/dana/code/folio', files: ['README.md', 'pyproject.toml'], rules: ['.gitignore', '.ignore'], state: 'linked', last_read: at(-5, 16, 20), last_result: at(-5, 16, 41), mark: 2 }
]
const [RIVET, TIDE, FOLIO] = projects().map(project => project.id)
const tideAt = { repository_id: 481920377, repository: 'harborlight/tide', commit: hex('tide-c', 40) }
const blob = file => `https://github.example/harborlight/tide/blob/${hex('tide-c', 40)}/${file}`

const projectIdea = (key, project_id, day, hour, type, audience, summary, reports, alternative, extra = {}) => ({
  id: hex(key, 32), revision: 1, recorded_at: sql(day, hour, 4), project_id, github: project_id === TIDE ? tideAt : null,
  recommendation: { summary, reports, alternative, type, audience }, history: [], checks: [], notes: [], agent: 'claude', ...extra
})
const discoverIdea = (key, topic, day, hour, reply, reports, check, extra = {}) => ({
  id: hex(key, 32), revision: 1, recorded_at: sql(day, hour, 30), history: [], checks: [], notes: [], agent: 'claude', ...extra,
  analysis: { reference: hex(key + 'ref', 24), reviewed: { selection: { topic, revision: 1, ids: reports.map(report => report.id) }, ask_checked: rfc(day, hour), github_checked: rfc(day, hour), reports }, reply: { kind: 'candidate', ...reply }, received: sql(day, hour, 10), assessment: { kind: 'supported', independent: true, same_need: true, gap_confirmed: true, ...check }, assessed: sql(day, hour, 30), idea_id: hex(key, 32), current: true, agent: 'claude' }
})
const report = (id, url, published, title, excerpt) => ({ id, url, published, title, excerpt, digest: hex(id, 64) })

export const ideas = () => [
  projectIdea('cache', RIVET, 0, 12, 'improvement', 'Rivet maintainers who debug slow builds',
    { title: 'Explain CI cache misses', observation: 'Three installs in a row missed the cache after the Node upgrade. Maintainers compared two run logs by hand to find out why.', need_line: 'Three misses after a Node upgrade', proposal: 'Show which part of a cache key changed since the last hit, so maintainers can fix a slow build without comparing runs by hand.', gap: 'A miss gives no comparison with the last hit. The part of the key that changed stays hidden.', gap_line: 'No comparison with the last hit' },
    [{ id: 'README.md#4', heading: 'Known problems', text: 'CI run #8421 missed the cache after the Node upgrade. Runs #8422 and #8423 missed it too, and each one downloaded every dependency again.', url: '' }, { id: 'README.md#7', heading: 'CI notes', text: 'Runs #8420 and #8421 used Node 20 and Node 22. The lockfile hash stayed 9f31 in both.', url: '' }],
    { id: 'Rivet cache logs', text: 'They show the requested key and whether the restore worked.', url: '' }),
  discoverIdea('webhook', 'webhook retries', -1, 15,
    { title: 'A sandbox for webhook retries', audience: 'Small teams that receive webhooks from a payment or chat service', need: 'Two teams replay failed events by hand because they cannot see how a retry will behave before it reaches production.', need_line: 'Two teams replay failed events by hand', proposal: 'Replay a stored event against a local handler with the sender’s real retry timing and headers.', alternative: 'Relaybin', existing_capability: 'It records incoming webhooks and sends them again on request.', gap: 'It needs a real recorded event first. Nobody can preview a retry schedule before the first failure.', gap_line: 'No preview without a recording', reports: [{ id: 'ask:41830022', quote: 'we copy the payload out of the logs and curl it at staging' }, { id: 'github:relaybin/relaybin#67', quote: 'I want to see what the third retry looks like before it happens for real' }], comparison: { id: 'github:relaybin/relaybin#67', quote: 'Relaybin only replays events that it has already recorded.' } },
    [report('ask:41830022', 'https://news.example/item?id=41830022', '2026-12-03', 'Ask HN: How do you test webhook retries?', 'Our payment provider retries for three days. When one of our handlers fails, we copy the payload out of the logs and curl it at staging. It takes an hour each time and we still miss the header that says which attempt it is.'), report('github:relaybin/relaybin#67', 'https://github.example/relaybin/relaybin/issues/67', '2026-11-18', 'Preview the retry schedule', 'I want to see what the third retry looks like before it happens for real. Relaybin only replays events that it has already recorded. We lost a day in October because our handler refused the second attempt.')],
    { source: 'Relaybin documentation, version 3.1', observation: 'Replay needs a recorded event. There is no schedule preview.' }),
  projectIdea('flaky', RIVET, -2, 10, 'feature', 'People who keep the test suite green',
    { title: 'Group flaky tests by failure', observation: 'The same timeout appears in 14 runs under nine different test names, so it looks like nine problems.', need_line: 'The same timeout appears in 14 runs', proposal: 'Group test failures by message and stack, then show the runs that share one cause.', gap: 'The history groups results by test name only. One cause that hits several tests stays split.', gap_line: 'History groups by test name only' },
    [{ id: 'README.md#9', heading: 'Test suite', text: 'The timeout "socket closed after 5000 ms" showed up in 14 runs last month under nine test names.', url: '' }, { id: 'package.json#scripts', heading: 'Script names', text: 'build, test, test:retry, release', url: '' }],
    { id: 'Jest retry report', text: 'It lists each test that passed after a retry.', url: 'https://docs.example/jest-retry' }, { agent: 'codex' }),
  projectIdea('maint', TIDE, -3, 9, 'feature', 'On-call engineers',
    { title: 'Pause alerts during maintenance', observation: 'Planned restarts still page the on-call team. The README tells people to mute the whole channel first.', need_line: 'Planned restarts still page the on-call team', proposal: 'Let a planned restart hold back its own alerts and bring them back when the service is healthy.', gap: 'Mute covers every service or none. It also stays on until someone remembers to end it.', gap_line: 'Mute covers everything or nothing' },
    [{ id: 'README.md#3', heading: 'Before you restart', text: 'Mute #alerts by hand before a planned restart, and remember to unmute it. We forgot twice in November.', url: blob('README.md') }, { id: 'README.md#5', heading: 'Limits', text: 'Alert rules apply to the whole workspace.', url: blob('README.md') }],
    { id: 'Pagerline mute', text: 'It silences all notifications for a chosen time.', url: 'https://pagerline.example/docs/mute' }),
  discoverIdea('changelog', 'api changelogs', -4, 11,
    { title: 'A changelog for API consumers', audience: 'Developers who depend on other teams’ APIs', need: 'Breaking changes hide inside long release notes, and teams find them when a call fails.', need_line: 'Breaking changes hide in release notes', proposal: 'Compare two API descriptions and list only the changes that touch the calls a client makes.', alternative: 'Specdelta', existing_capability: 'It lists every difference between two API descriptions.', gap: 'It reports every change. It does not know which calls you use.', gap_line: 'Diffs ignore which calls you use', reports: [{ id: 'ask:41799120', quote: 'the one line that mattered was number 214' }, { id: 'github:specdelta/specdelta#133', quote: 'only show me the endpoints my client calls' }], comparison: { id: 'github:specdelta/specdelta#133', quote: 'Specdelta reports every change in the file.' } },
    [report('ask:41799120', 'https://news.example/item?id=41799120', '2026-11-29', 'Ask HN: How do you follow API changes?', 'We read a 300 line release note and the one line that mattered was number 214. Our import job failed for two days before we found it.'), report('github:specdelta/specdelta#133', 'https://github.example/specdelta/specdelta/issues/133', '2026-10-30', 'Filter by the calls a client makes', 'Specdelta reports every change in the file. Please only show me the endpoints my client calls. Our report has 90 entries and two of them affect us.')],
    { source: 'Specdelta 5.2 command reference', observation: 'No option filters by client usage.' }),
  projectIdea('fts', FOLIO, -5, 16, 'technology', 'People with more than 5,000 notes',
    { title: 'Use SQLite FTS5 for offline search', observation: 'Large notebooks take seconds to search because every search reads every note from disk.', need_line: 'Large notebooks take seconds to search', proposal: 'Move note search to SQLite FTS5 and keep the index beside the notebook.', gap: 'Every search reads every note. There is no index to reuse between searches.', gap_line: 'Every search reads every note' },
    [{ id: 'README.md#6', heading: 'Performance', text: 'Search takes about 4 seconds on a notebook with 6,200 notes.', url: '' }, { id: 'pyproject.toml#dependencies', heading: 'Dependencies', text: 'click 8.1, rich 13.9, watchfiles 0.24', url: '' }],
    { id: 'ripgrep', text: 'It searches files quickly, but it does not rank results or match word forms.', url: 'https://docs.example/ripgrep' }),
  projectIdea('zones', TIDE, -6, 14, 'improvement', 'Teams with people in more than one time zone',
    { title: 'Route after-hours alerts to the person on call in each time zone', observation: 'The handoff happens at 00:00 UTC. For two of the three rotations that is the middle of the working day.', need_line: 'A fixed UTC handoff misses local rotations', proposal: 'Let each rotation set its own local handoff time, and show who is on call now.', gap: 'Handoffs use one fixed UTC time. A rotation cannot follow local working hours.', gap_line: 'Handoffs ignore local time' },
    [{ id: 'README.md#8', heading: 'Rotations', text: 'Handoff is at 00:00 UTC for everyone. Istanbul and Lima asked for a local time.', url: blob('README.md') }],
    { id: 'Pagerline schedules', text: 'They hand over once a day at a fixed UTC time.', url: 'https://pagerline.example/docs/schedules' }),
  discoverIdea('inbox', 'email previews', -7, 10,
    { title: 'A local inbox for sample emails', audience: 'Reviewers who approve product emails', need: 'Reviewers rebuild test data to see an email again, because samples disappear when the mail server stops.', need_line: 'Reviewers rebuild fixtures to see old emails', proposal: 'Keep every sample email from a branch in a local file that reviewers can open later.', alternative: 'Mailnest', existing_capability: 'It catches outgoing emails on a developer’s computer.', gap: 'Samples disappear when the mail server stops. Nothing ties an email to the branch that made it.', gap_line: 'Samples vanish with the mail server', reports: [{ id: 'ask:41760087', quote: 'by the time I review it the container is gone' }, { id: 'github:mailnest/mailnest#412', quote: 'Please keep messages between restarts' }], comparison: { id: 'github:mailnest/mailnest#412', quote: 'Messages live in memory.' } },
    [report('ask:41760087', 'https://news.example/item?id=41760087', '2026-11-20', 'Ask HN: Reviewing transactional emails?', 'A developer sends me a link to a local mail viewer, but by the time I review it the container is gone. Then we seed the data again.'), report('github:mailnest/mailnest#412', 'https://github.example/mailnest/mailnest/issues/412', '2026-09-14', 'Keep messages between restarts', 'Messages live in memory. Please keep messages between restarts so that a reviewer can open them the next day.')],
    { source: 'Mailnest 1.21 documentation', observation: 'Storage is in memory by default, with no link to a branch.' }),
  projectIdea('links', FOLIO, -8, 9, 'feature', 'People who publish a notebook',
    { title: 'Check for broken links before publishing', observation: 'Moved pages leave stale references. Readers report them after a notebook is public.', need_line: 'Moved pages leave stale references', proposal: 'List links to moved or unpublished pages before a notebook goes out.', gap: 'The preview hides unpublished pages, so a broken link looks fine until a reader opens it.', gap_line: 'Preview hides unpublished pages' },
    [{ id: 'README.md#11', heading: 'Publishing', text: 'If you move a page, search for its old name by hand and fix the links.', url: '' }, { id: 'README.md#12', heading: 'Known problems', text: 'Two readers reported dead links in the public handbook.', url: '' }],
    { id: 'Folio preview', text: 'It shows the notebook as it will look.', url: '' })
]

// A search in the shape of the API. A source is null until it has finished.
export const page = (checked, leads, errors = {}, sources = ['github', 'ask']) => {
  const kept = leads.map(lead => lead.filter(one => sources.some(key => one.id.startsWith(key) && !errors[key]))).filter(lead => lead.length)
  const part = key => sources.includes(key) ? { checked, error: errors[key] ?? null, count: kept.flat().filter(one => one.id.startsWith(key)).length } : null
  return { ask: part('ask'), github: part('github'), leads: kept }
}
export const topics = () => {
  const lead = (...reports) => reports
  const webhook = [
    lead(report('ask:41830022', 'https://news.example/item?id=41830022', '2026-12-03', 'Ask HN: How do you test webhook retries?', 'Our payment provider retries for three days. When one of our handlers fails, we copy the payload out of the logs and curl it at staging. It takes an hour each time and we still miss the header that says which attempt it is.')),
    lead(report('github:relaybin/relaybin#67', 'https://github.example/relaybin/relaybin/issues/67', '2026-11-18', 'Preview the retry schedule', 'I want to see what the third retry looks like before it happens for real. Relaybin only replays events that it has already recorded. We lost a day in October because our handler refused the second attempt.')),
    lead(report('github:hookline/hookline#212', 'https://github.example/hookline/hookline/issues/212', '2026-12-14', 'Signature check fails when an event is replayed', 'The timestamp in the signature is old by the time we replay the event, so our check refuses it. We turned the check off on staging, which is not great.'), report('ask:41846610', 'https://news.example/item?id=41846610', '2026-12-15', 'Ask HN: Replaying signed webhooks?', 'I opened https://github.example/hookline/hookline/issues/212 yesterday. Replayed events fail our signature check because the timestamp is old. How do others handle this?')),
    lead(report('github:hookline/hookline#198', 'https://github.example/hookline/hookline/issues/198', '2026-11-30', 'Retries arrive out of order', 'The second attempt of event A can arrive after event B. Our handler applies B first and then overwrites it with the older state.')),
    lead(report('github:parcelkit/parcelkit#80', 'https://github.example/parcelkit/parcelkit/issues/80', '2026-10-22', 'Show the headers of each attempt', 'The dashboard shows the body but not the headers. We need the attempt number to know which retry we are looking at…'))
  ]
  const search = (days, hour, leads) => page(rfc(days, hour), leads)
  const [, hooks, , , changes, , , inbox] = ideas()
  const quiet = lead(report('github:tablekit/tablekit#51', 'https://github.example/tablekit/tablekit/issues/51', '2026-12-10', 'CSV export drops the header row', 'When the table is filtered, the export starts at the first row and the header is missing.'))
  return {
    'webhook retries': { topic: 'webhook retries', revision: 3, unchanged: false, schedule: { mode: 'manual', version: 0 }, analyses: [hooks.analysis], partial: null, complete: search(0, 9, webhook) },
    'api changelogs': { topic: 'api changelogs', revision: 1, unchanged: true, schedule: { mode: 'manual', version: 0 }, analyses: [changes.analysis], partial: null, complete: search(-4, 10, changes.analysis.reviewed.reports.map(one => [one])) },
    'email previews': { topic: 'email previews', revision: 1, unchanged: false, schedule: { mode: 'manual', version: 0 }, analyses: [inbox.analysis], partial: null, complete: search(-7, 9, inbox.analysis.reviewed.reports.map(one => [one])) },
    'csv exports': { topic: 'csv exports', revision: 1, unchanged: false, schedule: { mode: 'manual', version: 0 }, analyses: [], partial: null, complete: search(-9, 13, [quiet]) }
  }
}

// What a read of a new or linked project finds. Text is offered item by item.
export const items = {
  kite: [
    ['README.md#1', 'Kite', 'Kite is a command line tool that publishes release archives for small projects.', 'new'],
    ['README.md#2', 'Release', 'Pushing a tag publishes the release. The tag publishes even when CHANGELOG.md has no entry for it.', 'new'],
    ['README.md#3', 'Before you tag', 'Check the changelog by hand before you tag. We published three releases without notes this autumn: 1.8.0, 1.8.2 and 1.9.1.', 'new'],
    ['README.md#4', 'Undo a release', 'There is no undo. Delete the archive in the bucket, then delete the tag. Tell people in #releases, because their mirrors keep the old file for a day.', 'new'],
    ['README.md#5', 'Local setup', 'export KITE_TOKEN=password=example-not-real', 'secret'],
    ['package.json#about', 'Name and description', 'kite. Publish release archives from a tag.', 'new'],
    ['package.json#dependencies', 'Dependencies', 'commander 12.1, tar 7.4, undici 6.21, semver 7.6', 'new'],
    ['package.json#scripts', 'Script names', 'build, test, release', 'new']
  ].map(([id, heading, text, state]) => ({ id, file: id.split('#')[0], heading, text, state })),
  rivet: [
    ['README.md#4', 'Known problems', 'CI run #8421 missed the cache after the Node upgrade. Runs #8422 and #8423 missed it too, and each one downloaded every dependency again.', 'shared'],
    ['README.md#7', 'CI notes', 'Runs #8420 and #8421 used Node 20 and Node 22. The lockfile hash stayed 9f31 in both.', 'shared'],
    ['README.md#9', 'Test suite', 'The timeout "socket closed after 5000 ms" showed up in 14 runs last month under nine test names.', 'new'],
    ['README.md#10', 'Release', 'Releases are cut every second Tuesday. The last three waited for a green run for more than two hours.', 'new'],
    ['package.json#dependencies', 'Dependencies', 'esbuild 0.24, jest 29.7, tar 7.4, undici 6.21', 'new'],
    ['package.json#scripts', 'Script names', 'build, test, test:retry, release', 'new']
  ].map(([id, heading, text, state]) => ({ id, file: id.split('#')[0], heading, text, state }))
}
export const answers = {
  kite: [
    ['feature', 'Stop a release that has no changelog entry', 'Maintainers who publish Kite releases', 'Three releases went out without notes this autumn, and the check is done by hand.', 'Three releases went out without notes', 'Check that the changelog has an entry for the tag, and stop the release if it is missing.', 'A tag publishes even when the changelog has no entry. Nothing checks it first.', 'Nothing checks the changelog first', 'Release checklist in the README', 'It reminds people to look at the changelog before they tag.', ['README.md#2', 'README.md#3']],
    ['improvement', 'Undo a release from the command line', 'Maintainers who publish Kite releases', 'Removing a bad release takes three manual steps, and mirrors keep the old file for a day.', 'Removing a bad release takes three manual steps', 'Add one command that removes the archive and the tag, then lists the mirrors that still hold the file.', 'Each step is manual, and nobody can see which mirrors still serve the old file.', 'Nobody sees which mirrors are stale', 'Bucket console', 'It deletes one archive at a time.', ['README.md#4']]
  ],
  rivet: [['improvement', 'Show what a release is waiting for', 'People who cut Rivet releases', 'The last three releases waited more than two hours for a green run.', 'Releases wait hours for a green run', 'Show the checks that hold a release back, with the slowest one first.', 'The release page shows only that it waits, not which check it waits for.', 'The page hides which check is slow', 'Rivet release page', 'It shows whether a release is ready.', ['README.md#10', 'README.md#9']]]
}

// 1, 6 and 12 sources, long and non-English text
const WORDS = [
  ['Rivet', 'Explain CI cache misses', 'Three misses after a Node upgrade', 'No comparison with the last hit', 'improvement', 'Rivet maintainers'],
  ['Oʻquv markazi', 'Oʻqituvchi dars jadvalini oʻzi oʻzgartira olsin', 'Jadval har hafta qoʻlda qayta yoziladi', 'Oʻzgarishni oʻquvchilar koʻrmaydi', 'feature', 'Oʻquv markazi oʻqituvchilari va maʼmurlari'],
  ['Учёт смен', 'Показывать, кто принял смену в клинике', 'Две клиники не знают, кто принял смену', 'Нет подтверждения приёма', 'feature', 'Медсёстры и старшие смены'],
  ['Çağrı Masası', 'Aynı şikâyeti tek kayıtta birleştir', 'Aynı arıza on iki kez kaydedilmiş', 'Kayıtlar arasında bağlantı yok', 'improvement', 'Çağrı masası çalışanları'],
  ['Folio', 'Check for broken links before publishing', 'Moved pages leave stale references', 'Preview hides unpublished pages', 'feature', 'People who publish a notebook'],
  ['Gʻazna', 'Gʻazna hisobotini bank koʻchirmasi bilan solishtirish', 'Buxgalter ikki jadvalni qoʻlda solishtiradi', 'Farq qaysi qatorda ekani koʻrinmaydi', 'technology', 'Kichik korxona buxgalterlari'],
  ['Meridian', 'Replace the nightly export that locks the reporting database for forty minutes with a streaming copy that finance can start again after any failed step', 'The nightly export locks reports for forty minutes', 'A failed export starts again from zero', 'technology', 'Finance analysts who open their reports before nine in the morning'],
  ['Quill', 'Show who changed a shared snippet', 'Two people overwrote the same snippet', 'Snippets keep no history', 'feature', 'Support teams'],
  ['Atlas Notes', 'Import a folder without renaming files', 'New users rename hundreds of files first', 'Import refuses spaces in names', 'improvement', 'People who move from another notes app'],
  ['Склад 24', 'Сверять остатки со сканером без интернета', 'На складе пропадает связь', 'Приложение требует сеть', 'feature', 'Кладовщики'],
  ['Pebble', 'Warn before a schema change breaks old clients', 'Old clients stop after a schema change', 'Checks cover the new version only', 'improvement', 'API maintainers'],
  ['Harbor', 'Keep a short record of every manual fix', 'The same manual fix was done five times', 'Fixes stay in chat', 'feature', 'On-call engineers']
]
export const many = (total, sourcesCount) => {
  const names = WORDS.slice(0, sourcesCount).map(word => word[0])
  const list = names.map((name, index) => ({ ...projects()[0], id: hex('p' + name, 16), name, root: '/home/dana/code/' + index, mark: index, last_read: at(-index, 10, 5), last_result: at(-index, 10, 30) }))
  const made = Array.from({ length: total }, (_, index) => {
    const word = WORDS[index % sourcesCount], day = -Math.floor(index * 0.7), again = Math.floor(index / sourcesCount), one = index % 3 === 1
    return projectIdea(`many${index}`, list[index % sourcesCount].id, day, 18 - index % 8, word[4], word[5],
      { title: again ? [word[1], word[3], word[2]][again % 3] : word[1], observation: word[2] + '. The person who reported it had to repeat the work.', need_line: word[2], proposal: word[1] + '.', gap: word[3] + '.', gap_line: word[3] },
      Array.from({ length: one ? 1 : 2 + (index % 5 === 0) + (index % 7 === 0) }, (_, place) => ({ id: `README.md#${place + 2}`, heading: 'Known problems', text: word[2] + '.', url: '' })),
      { id: 'README', text: 'It describes the current steps.', url: '' }, index % 11 === 5 ? { history: [{ version: 1, state: 'saved', decided_at: sql(day, 19) }] } : {})
  })
  return { projects: list, ideas: made }
}
export const longText = 'The nightly export locks the reporting tables while it copies them, so every report that finance opens before nine in the morning waits or fails. The team wrote a page of instructions for starting the export again, but each failed step means the whole copy starts from the first table. Last month this happened on eleven working days, and on four of them the report for the board was late. People now keep private copies of the numbers in spreadsheets, which do not match each other or the database. A smaller batch size reduced the lock from sixty minutes to forty, but it did not remove it, and a larger server made no difference because the lock is held for the length of the copy. The database vendor offers a read copy that follows the main one, but its documentation says that schema changes stop the copy until someone starts it again by hand. Finance asked for one thing: a report that opens at eight, with numbers that match, on a day when the export failed at three.'
export { projectIdea, discoverIdea, report, RIVET, TIDE, FOLIO, tideAt }
