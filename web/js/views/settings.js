import { h, put, button, go, act, back, badge, time, say, seg, dialog, notice, copy, counts, facts, icon, focus, outside, redraw, MAC } from '../ui.js'
import { get, prepare, approve, trouble } from '../api.js'
import { need, refresh, store } from '../state.js'
import { removal } from '../removal.js'
import { AGENTS } from '../gates.js'
import { size, bytes, count, at } from '../format.js'

export const section = 'settings'
const PAGES = [['/settings', 'General'], ['/settings/agents', 'Agents'], ['/settings/sharing', 'Sharing'], ['/settings/data', 'Your data'], ['/settings/about', 'About']]
export const frame = (path, ...content) => h('div.split', h('aside', h('p.page-name', 'Settings'), h('nav.places', { 'aria-label': 'Settings' }, PAGES.map(([href, name]) => h('a', { href, 'aria-current': href === path ? 'page' : null, 'data-keep': href }, name)))), h('div.wide', content))
export const row = (name, text, control, more) => h('li', h('div', h('p.strong', name), text && h('p.soft', text)), control, more && h('div.full', more))

export const title = data => ({ general: 'Settings', sharing: 'Sharing', data: 'Your data', about: 'About' })[data.page]
export const load = async ({ params }) => {
  const page = params.page ?? 'general'
  if (!['general', 'sharing', 'data', 'about'].includes(page)) throw Object.assign(new Error(), { status: 404 })
  await need('projects', 'schedule')
  if (page === 'sharing') { const [run, runs] = await Promise.all([store.state.run ? get(`/runs/${store.state.run.id}`) : null, lastRuns()]); return { page, run, runs } }
  if (page === 'data') return { page, data: await get('/data') }
  return { page }
}
// Runs are a part of the activity, which comes in pages.
const lastRuns = async () => {
  const runs = []
  for (let before = 0; before != null && runs.length < 6;) {
    const page = await get(`/activity${before ? `?before=${before}` : ''}`).catch(error => { if (error.code === 'not_built') return { events: [], more: null }; throw error })
    runs.push(...page.events.filter(one => one.kind === 'run' && one.ended)); before = page.more
  }
  return runs.slice(0, 6)
}
export const render = (data, ctx) => ({ general, sharing, data: yours, about })[data.page](data, ctx)

const save = async (body, after) => { try { await prepare('/settings', body); await refresh('state'); after(null) } catch (error) { after(error) } }
const general = (_, ctx) => {
  const root = h('div.fill'); let wrong = null
  const theme = value => save({ theme: value }, error => { wrong = error && `Your choice was not saved. ${error.message}`; draw() })
  const keys = [[[MAC ? '⌘' : 'Ctrl', 'K'], 'Search and commands'], [['↑', '↓'], 'Move between ideas'], [['Enter'], 'Open an idea'], [['Esc'], 'Go back'], [['S'], 'Save'], [['D'], 'Dismiss'], [['I'], 'Mark as implemented'], [['Z'], 'Undo the last decision']]
  const draw = () => redraw(root, frame('/settings', h('h1', { tabindex: -1 }, 'General'), wrong && say(wrong, { kind: 'alert' }),
    h('ul.settings', row('Theme', 'System follows your computer.', seg('Theme', [['system', 'System'], ['light', 'Light'], ['dark', 'Dark']], store.state.settings.theme, theme)),
      row('Keys', 'Letters work only while an idea in a list has focus.', null, h('ul.keys', keys.map(([names, text]) => h('li', h('span', names.map(name => h('kbd', name))), text)))),
      row('Quit NeedHound', 'Stops NeedHound on this computer. Your library stays.', button('Quit', quit)))))
  ctx.changed = draw; draw()
  return root
}
export const quit = () => {
  const { run, runner } = store.state, plans = store.schedule?.targets.filter(one => one.schedule.mode === 'review_first').length ?? 0
  dialog('Quit NeedHound?', close => [
    run && h('p', h('span.strong', 'A run is open. '), run.read_at ? `${AGENTS[run.agent]} has read the text for ${run.target.name}. A result cannot arrive after you quit.` : `Nobody has read the text for ${run.target.name} yet. It will not be shared.`),
    runner.active && h('p', h('span.strong', 'Schedules are running. '), plans ? `${count(plans, 'schedule')} will stop. After the next start, schedules stay off until you turn them on.` : 'None is set, so nothing stops.'),
    !run && !runner.active && h('p', 'Nothing is running. Your library stays on this computer.'), h('p.soft', 'To open it again, run ', h('span.mono', 'needhound'), ' in a terminal.'),
    h('div.row-btns', button('Quit', async () => { try { await approve('/quit'); close(); trouble.dispatchEvent(new Event('quit')) } catch (error) { notice(`NeedHound did not stop. ${error.message}`, { kind: 'alert' }) } }, { kind: 'main' }), button('Cancel', () => close(), { kind: 'quiet' }))])
}

const sharing = ({ run, runs }, ctx) => {
  const root = h('div.fill'); let wrong = null
  const draw = () => {
    const blocked = store.state.settings.sharing_blocked, live = run && store.state.run
    const block = event => { const on = event.target.checked; save({ sharing_blocked: on }, async error => {
      // Another tab may have opened the run, so this page must know it before it offers to stop it.
      if (error?.code === 'run_open') try { await refresh('state'); run = store.state.run && await get(`/runs/${store.state.run.id}`) } catch {}
      if (!ctx.active()) return
      wrong = error && (error.code === 'run_open' ? { text: 'A run is open, so sharing is not blocked yet. Stop the run to block it.', actions: button('Stop the run and block sharing', async () => { try { await refresh('state'); if (store.state.run) await approve(`/runs/${store.state.run.id}/stop`) } catch {} await save({ sharing_blocked: true }, error => { wrong = error && { text: `Not saved. ${error.message}` } }); ctx.reload() }, { kind: 'main' }) } : { text: `Not saved. ${error.message}` }); draw(); if (error) focus(root.querySelector('.say.is-alert')) }) }
    redraw(root, frame('/settings/sharing', h('h1', { tabindex: -1 }, 'Sharing'), wrong && say(wrong.text, { kind: 'alert', actions: wrong.actions }),
      h('ul.settings', row('Block all sharing', blocked ? 'No text can leave NeedHound for an agent. The block stays on after a restart.' : 'While this is off, you still approve every text one by one.', h('input.switch', { type: 'checkbox', role: 'switch', checked: blocked, 'aria-label': 'Block all sharing', 'data-keep': 'block', onchange: block }))),
      h('section.part', h('h2', 'Open now'), live ? h('div.panel.stack', h('p.strong', `${AGENTS[run.agent]} ${run.read_at ? 'read this text' : 'may read this text'}`), facts([['For', run.target.name], ['Read', run.read_at ? time(run.read_at) : 'Not yet'], ['Result', run.allow_result ? 'One is allowed' : 'Not allowed'], ['Size', bytes(run.bytes)]]), run.text && h('details', h('summary.link', 'Show the exact text'), h('pre.exact', { tabindex: 0 }, run.text)), h('div.row-btns', go('Open the run', `/runs/${run.id}`, { kind: 'main' }), button('Stop this run', async () => { try { await approve(`/runs/${run.id}/stop`) } catch {} await refresh('state'); ctx.reload() }))) : h('p.soft', 'No agent can read anything now.')),
      h('section.part', h('h2', 'Last runs'), runs.length ? h('ul.ledger.runs', runs.map(one => h('li.entry', h('div', h('a.entry-title', { href: one.link, 'data-keep': one.id }, one.target.name), h('p.small.faint', one.text)), h('p.small', one.left_computer ? `${bytes(one.out.bytes)} to ${one.out.left}` : 'Nothing was read'), h('p.small.faint', time(one.started))))) : h('p.soft', 'You have not shared anything yet.'))))
  }
  ctx.changed = async () => { if (Boolean(store.state.run) !== Boolean(run)) return ctx.reload(); if (run) run = await get(`/runs/${run.id}`); draw() }
  draw()
  return root
}

const yours = ({ data }, ctx) => {
  const topics = store.schedule.targets.filter(one => one.kind === 'discover'), projects = store.projects, none = !Object.values(data.counts).some(Boolean)
  const gone = name => () => { ctx.reload(); notice(`${name} was removed.`) }
  const point = (glyph, text) => h('li', icon(glyph, 18), h('span', text))
  return frame('/settings/data', h('h1', { tabindex: -1 }, 'Your data'), h('p.lead', 'Everything NeedHound knows is in one folder on this computer.'),
    counts([['Projects', data.counts.projects], ['Topics', data.counts.topics], ['Ideas', data.counts.ideas], ['Runs', data.counts.runs]]),
    h('ul.settings', row('Folder', [h('span.mono', data.path), `, ${size(data.bytes)}`], button('Copy the path', event => copy(data.path, event.currentTarget), { glyph: 'copy' }))),
    h('div.two.part', h('section', h('h2', 'Stored here'), h('ul.points', point('check', 'Ideas, your decisions and the evidence each idea cites'), point('check', 'Folder paths, repository names and topics'), point('check', 'When something was read or shared, and its size'))),
      h('section', h('h2', 'Never stored'), h('ul.points', point('close', 'The full text that was read or shared'), point('close', 'Agent accounts, keys or plan details'), point('close', 'Statistics about how you use it. NeedHound has no server')))),
    !none && h('section.part', h('h2', 'Remove one project or topic'), h('p.soft', 'A project goes with its ideas and decisions. A topic goes with its reports, and its ideas stay. You see the exact numbers first.'), h('ul.settings', [...projects.map(one => h('li', h('div.entry-name', badge(one), h('p.strong', one.name)), button('Remove project', () => removal('project', one.id, one.name, gone(one.name)), { kind: 'slim', name: `Remove project ${one.name}`, title: null }))), ...topics.map(one => h('li', h('div.entry-name', badge({}), h('p.strong', one.name)), button('Remove topic', () => removal('topic', one.target, one.name, gone(one.name)), { kind: 'slim', name: `Remove topic ${one.name}`, title: null })))])),
    h('section.part', h('h2', 'Delete all data'), h('ul.settings', row('Everything NeedHound knows', none ? 'There is nothing to delete yet.' : 'Projects, topics, ideas, decisions and settings. This cannot be undone.', button('Delete all data', () => removal('everything', null, 'all data', () => { ctx.go('/welcome'); notice('All data was deleted.', { keep: true }) }), { kind: 'danger', disabled: none })))))
}

const about = () => frame('/settings/about', h('h1', { tabindex: -1 }, 'About'),
  h('ul.settings', row('Version', null, h('span.mono', store.state.app)), row('Address', 'It stays the same after a restart, unless another program uses it.', h('span.mono', `127.0.0.1:${store.state.port ?? location.port}`)), row('Stop from a terminal', null, h('span.mono', 'needhound stop')), row('Example', 'One fictional idea that shows how to read a trail.', go('See the example', '/example'))),
  h('section.part', h('h2', 'Open-source licences'), h('p.soft', 'NeedHound includes these typefaces under the SIL Open Font License 1.1.'), h('ul.settings', [['National Park', 'national-park'], ['Onest, for Cyrillic', 'onest'], ['Atkinson Hyperlegible Mono', 'atkinson-mono'], ['JetBrains Mono, for Cyrillic', 'jetbrains-mono']].map(([name, file]) => row(name, null, h('a.btn.slim', { href: `/assets/fonts/${file}-OFL.txt`, target: '_blank', rel: 'noopener', 'data-keep': file, 'aria-label': `Licence of ${name}` }, 'Licence', icon('out', 16)))))))
