// Permanent removal of a project, a topic or everything. Counts first, then one approval.
import { h, button, act, dialog, counts, say, waiting, notice, field, focus, go, copy } from './ui.js'
import { prepare, approve, cancel } from './api.js'
import { refresh } from './state.js'
import { list } from './format.js'

const STOPS = { run: 'the open run', schedule: 'its schedule', runner: 'the schedule runner' }
const KEEPS = { project: 'Your own files are not touched. Discover and other projects stay.', topic: 'Ideas from this topic stay, with the reports they cite.', everything: 'NeedHound itself, your project files and your agents’ own settings stay.' }
export const removal = async (kind, target, name, done, { disconnect } = {}) => {
  let offer, trouble, working = false, changed = false, typed = ''
  const ask = async () => { offer = await prepare('/removal', target ? { kind, target } : { kind }) }
  try { await ask() } catch (error) { return notice(error.message, { kind: 'alert' }) }
  const all = kind === 'everything'
  const node = dialog(all ? 'Delete all data?' : `Remove ${name}?`, (close, draw) => {
    if (working) return [waiting(all ? 'Deleting all data' : `Removing ${name}`), h('p.soft', 'NeedHound first stops related work, then deletes in one step.')]
    const c = offer.counts, input = all && h('input.input', { type: 'text', autocomplete: 'off', spellcheck: 'false', 'data-keep': 'confirm', oninput: event => { typed = event.target.value } })
    if (input) input.value = typed
    const confirm = input && field('Type delete to confirm', input)
    const pairs = kind === 'topic' ? [['Reports', c.reports], ['Results', c.results], ['Runs', c.runs]] : all ? [['Projects', c.projects], ['Topics', c.topics], ['Ideas', c.ideas], ['Runs', c.runs]] : [['Ideas', c.ideas], ['Saved', c.saved], ['Dismissed', c.dismissed], ['Implemented', c.implemented], ['Results', c.results], ['Runs', c.runs]]
    const run = async () => {
      if (all && typed !== 'delete') return confirm.wrong('Type the word delete, in small letters.')
      working = true; trouble = null; draw(); node.querySelector('h2').focus()
      try { await approve('/removal', { nonce: offer.nonce, ...(all && { confirm: 'delete' }) }); working = false; offer = null; close(true); await refresh('state', 'library', 'projects', 'schedule'); done() }
      catch (error) {
        working = false
        if (error.code === 'stale' || error.code === 'expired') { changed = error.code; try { await ask() } catch {} } else trouble = error.message
        if (!node.isConnected) return notice(trouble ? `Nothing was deleted. ${trouble}` : 'Nothing was deleted, because something changed.', { kind: 'alert' })
        draw(); focus(node.querySelector('.say.is-alert'))
      }
    }
    return [
      changed && say(changed === 'expired' ? 'This review expired. Nothing was deleted. The numbers below are new.' : 'Something changed since you opened this. Nothing was deleted. Check the new numbers.', { kind: 'alert' }),
      trouble && say(`Nothing was deleted. ${trouble}`, { kind: 'alert' }),
      h('p', all ? 'This deletes every project, topic, idea, decision and setting in NeedHound.' : kind === 'topic' ? 'This deletes the reports, results and schedule of this topic.' : 'This deletes the project and everything NeedHound knows about it.'),
      counts(pairs), offer.stops.length > 0 && h('p', h('span.strong', 'Stops first: '), list([...new Set(offer.stops.map(one => all && one !== 'run' ? 'all schedules' : STOPS[one]))]), '.'),
      h('p', KEEPS[kind], ' ', h('span.strong', 'This cannot be undone.'), ' It also cannot recall text that an agent already read.'),
      all && h('p', h('a.link', { href: '/settings/agents' }, 'Remove NeedHound from your agents first')),
      disconnect && say('To stop reads and keep the ideas, disconnect the project instead.', { actions: button('Disconnect instead', () => { close(); disconnect() }) }),
      confirm, h('div.row-btns', button(all ? 'Delete all data' : kind === 'topic' ? 'Remove topic' : 'Remove project', run, { kind: 'danger main', keep: 'remove' }), button('Cancel', () => close(), { kind: 'quiet' }))]
  }, { onclose: value => { if (!value && offer) cancel('/removal', { nonce: offer.nonce }).catch(() => {}) } })
}
