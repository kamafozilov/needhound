import { h, button, go, act, icon, card, say, time, command, notice, waiting, redraw, focus, outside } from '../ui.js'
import { get, approve } from '../api.js'
import { need, store, changes } from '../state.js'
import { AGENTS, ready as canShare } from '../gates.js'
import { draft } from '../draft.js'
import { frame } from './settings.js'
import { at } from '../format.js'

export const section = 'settings'
export const title = () => 'Agents'
export const load = async () => { await need(); return { agents: await get('/agents') } }

const METHODS = { account: 'With an account', api_key: 'With an API key', provider: 'Through a cloud provider' }
const SETUP = { claude: 'https://code.claude.com/docs/en/setup', codex: 'https://learn.chatgpt.com/docs/codex/cli' }
export const render = ({ agents }, ctx) => {
  const root = h('div.fill'), waits = ctx.query.get('back') === 'text' && draft.back; let checking = false, working = null, failed = {}
  const ready = () => agents.some(one => one.agent === waits.agent && canShare(one))
  const never = () => agents.every(one => one.found == null), checked = () => Math.max(0, ...agents.map(one => one.checked ?? 0))
  // The sidebar shows the same agents.
  const tell = () => { store.agents = agents; changes.dispatchEvent(new Event('state')) }
  const check = async () => { checking = true; draw(); try { agents = await approve('/agents/check'); failed = {}; tell() } catch (error) { notice(`The check did not finish. ${error.message}`, { kind: 'alert' }) } checking = false; if (ctx.active()) draw() }
  // Repair is a removal and an addition. If it stops half way, the card shows what is true now.
  const change = async (one, verb, ...steps) => {
    working = `${one.agent}-${verb}`; delete failed[one.agent]; draw()
    try { for (const step of steps) agents = await approve(`/agents/${one.agent}/${step}`, { command: one.commands[step] }) }
    catch (error) { failed[one.agent] = { verb, error }; try { agents = await get('/agents') } catch {} }
    working = null; tell(); if (!ctx.active()) return
    draw(); if (failed[one.agent]) focus(root.querySelector(`#${one.agent} .say.is-alert`)); else notice(verb === 'remove' ? `NeedHound was removed from ${AGENTS[one.agent]}.` : `${AGENTS[one.agent]} knows NeedHound now. ${one.signed_in === false ? 'Sign in there, then check this computer again.' : 'Start a new session there to use it.'}`)
  }
  ctx.changed = async () => { if (checking || working) return; const now = await get('/agents'); if (!ctx.active() || checking || working) return; agents = now; draw() }
  const failure = (one, name) => {
    const { verb, error } = failed[one.agent], said = error.code === 'invalid', sure = said || error.code === 'stale'
    const kept = verb === 'remove' ? 'Nothing was removed.' : verb === 'add' ? 'Nothing was added.' : one.added === false && !one.taken ? 'The old entry is gone, and the new one was not added.' : 'The old entry is still there.'
    return say(h('span', { class: said && 'mono' }, error.message), { kind: 'alert', title: said ? `The command failed. ${kept} ${name} said:` : sure ? kept : 'NeedHound could not finish.' })
  }
  const stage = (state, name, detail) => h('li', { class: `is-${state}` }, h('span.strong', name), h('span.small', detail))
  const block = one => {
    const name = AGENTS[one.agent], start = one.agent, known = one.found != null, out = one.found && one.signed_in === false, old = one.added && one.command_matches === false, off = one.added && !old && one.off, ready = one.found && one.added && !old && !off && !out && !one.problem
    const stages = h('ol.stages', { 'aria-label': `${name} setup` },
      stage(!known ? 'never' : one.found ? 'done' : 'stop', 'Installed', !known ? 'Not checked' : one.found ? one.version ? `Version ${one.version}` : 'Version not known' : 'Not found by NeedHound'),
      stage(!one.found || one.signed_in == null ? 'never' : one.signed_in ? 'done' : 'stop', 'Signed in', !one.found ? 'Not checked' : one.signed_in == null ? 'Unknown' : one.signed_in ? METHODS[one.method] ?? 'Yes' : 'Signed out'),
      stage(!one.found || one.added == null ? 'never' : one.taken || old || off ? 'stop' : one.added ? 'done' : 'never', 'Added to its settings', !one.found ? 'Not checked' : one.added == null ? 'Unknown' : one.taken ? 'The name is taken' : old ? 'With an old path' : off ? 'Turned off there' : one.added ? 'Yes' : 'Not yet'),
      stage(one.seen && one.added ? 'done' : 'never', 'Connected to NeedHound', one.seen && one.added ? ['Last ', time(one.seen.at, at)] : one.added && !old && !off ? 'At the first run' : 'Not yet'))
    const doing = verb => working === `${one.agent}-${verb}`
    const state = !known ? ['Not checked'] : one.found === false ? ['Not found'] : ready ? [one.seen ? 'Connected' : 'Added', 'is-good'] : one.added ? ['Needs attention'] : ['Not connected']
    return h('section.card.agent', { id: one.agent, 'aria-label': name }, h('header.card-head', icon('terminal'), h('h2', name), h('span.state', { class: state[1] }, state[1] && icon('done', 14), state[0])), stages, h('div.card-pad.stack',
      failed[one.agent] ? failure(one, name) : one.problem && say(h('span', { class: one.problem.said && 'mono' }, one.problem.text), { kind: 'alert', title: one.problem.said ? `The check of ${name} did not finish. ${name} said:` : 'The check did not finish.' }),
      one.found === false && say([`NeedHound looks only where the terminal that started it looks. `, outside(`Install ${name}`, SETUP[one.agent]), ` if needed. Quit NeedHound and start it from a terminal where ${start} works. Then check again.`]),
      out && say(['Sign in there yourself. Run ', h('span.mono', start), ' in a terminal, then check again. NeedHound never sees your account.']),
      one.method === 'api_key' && one.signed_in && say('This agent uses an API key. Runs may be billed separately.'),
      one.method === 'provider' && one.signed_in && say('This agent uses a cloud provider. Runs may be billed there.'),
      off && say(['The entry ', h('span.mono', 'needhound'), ` is turned off in your ${name} settings, so ${name} does not start it. Turn it on there, then check again.`]),
      one.taken ? say(['Another server in ', name, ' already uses the name ', h('span.mono', 'needhound'), '. NeedHound does not change it. Rename or remove that server, then check again.'], { kind: 'alert' })
        : old ? [h('p', `NeedHound moved since you added it, so ${name} cannot start it. Repair removes the old entry and adds this one:`), command(one.commands.add), h('div.row-btns', doing('repair') ? waiting('Repairing') : button('Repair', () => change(one, 'repair', 'remove', 'add'), { kind: 'main', name: `Repair ${name}`, title: null }))]
        : one.found && one.added === false ? [h('p', `This command adds NeedHound to your ${name} settings. It calls no model.`), command(one.commands.add), h('div.row-btns', doing('add') ? waiting('Adding') : button(`Add to ${name}`, () => change(one, 'add', 'add'), { kind: 'main' }), h('span.small.faint', 'Or copy it and run it yourself.'))]
        : one.added ? h('p.small.soft', one.seen ? ['It named itself ', h('span.mono', [one.seen.name, one.seen.version].filter(Boolean).join(' ')), '. '] : null, doing('remove') ? waiting('Removing') : act(`Remove from ${name}`, () => change(one, 'remove', 'remove'))) : null))
  }
  const other = agents[0].commands
  const draw = () => redraw(root, frame('/settings/agents', { note: 'Your own Claude Code or Codex does the thinking. You start it, and NeedHound hands it only the text you approve.', acts: checking ? waiting('Checking this computer') : button('Check this computer', check, { glyph: 'again', kind: never() ? 'main' : '' }) },
    waits && say(ready() ? `${AGENTS[waits.agent]} knows NeedHound now. Your text for ${waits.name} is not shared yet.` : `Your text for ${waits.name} waits while you connect ${AGENTS[waits.agent]}. Nothing is shared.`, { actions: go('Back to the text', waits.href, { kind: ready() ? 'main' : '', keep: 'back-to-text' }) }),
    agents.map(block),
    h('p.small.faint.after-cards', checked() ? ['Last checked ', time(checked(), at), '. '] : 'Not checked yet. ', 'The check runs each program’s version, sign-in and settings commands. They may contact their provider.'),
    card('Another MCP client', {}, h('div.card-pad.stack', h('p.soft', 'Any client that starts a local MCP server works. Add this command:'), command(other.server), h('details', h('summary.link', 'Show it as settings text'), h('pre.exact', { tabindex: 0 }, JSON.stringify({ mcpServers: { needhound: { command: other.program, args: ['mcp'] } } }, null, 2)))))))
  draw()
  return root
}
