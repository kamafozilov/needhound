// Search and commands. It only opens places. It never saves, shares, deletes or contacts anything.
import { h, put, button, badge, icon, waiting, say, notice } from '../ui.js'
import { need, store } from '../state.js'
import { prepare } from '../api.js'
import { refresh } from '../state.js'
import { idea } from '../model.js'
import { recent } from '../draft.js'
import { number } from '../format.js'

const plain = text => (text ?? '').normalize('NFKD').replace(/[\u0300-\u036f]/g, '').replace(/[ʻʼ‘’'`]/g, '').toLowerCase()
const STATE = item => item.resolved ? 'Resolved' : { dismissed: 'Dismissed', implemented: 'Implemented', saved: 'Saved' }[item.decision]
const PLACES = [['Home', '/', 'home'], ['Ideas', '/ideas', 'ideas'], ['Discover', '/discover', 'discover'], ['Schedule', '/schedule', 'schedule'], ['Activity', '/activity', 'activity'], ['Projects', '/projects', 'projects'], ['Saved ideas', '/library/saved', 'bookmark'], ['Settings', '/settings', 'settings']]
const COMMANDS = [['Add a project', '/add', 'plus', 'link folder github repository'], ['Search public reports', '/discover', 'discover', 'new topic start a search'], ['Connect an agent', '/settings/agents', 'terminal', 'claude code codex mcp'], ['Block or allow sharing', '/settings/sharing', 'lock', 'access'], ['Your data', '/settings/data', 'folder', 'delete remove'], ['See the example', '/example', 'info', 'help']]
let shown = null
export const search = async ctx => {
  if (shown) return shown.querySelector('input').focus()
  const opener = document.activeElement
  const input = h('input.find-input', { type: 'text', role: 'combobox', autocomplete: 'off', spellcheck: 'false', placeholder: 'Search ideas, projects, topics and commands', 'aria-label': 'Search', 'aria-expanded': 'true', 'aria-controls': 'found', 'aria-autocomplete': 'list' })
  const list = h('div.found', { id: 'found', 'aria-label': 'Results' }), status = h('p.sr', { role: 'status' })
  const node = h('dialog.find', { 'aria-label': 'Search and commands' }, h('div.find-top', icon('search', 18), input, button('', () => close(), { kind: 'icon', glyph: 'close', name: 'Close search' })), list, h('div.find-foot', [['↑ ↓', 'Move'], ['Enter', 'Open'], ['Esc', 'Close']].map(([keys, text]) => h('span.key', keys.split(' ').map(key => h('kbd', key)), text))), status)
  const close = focus => { node.close(); node.remove(); shown = null; if (focus !== false && opener?.isConnected) opener.focus({ preventScroll: true }) }
  node.shut = () => close(false)
  let data = null, failed = null, options = [], at = 0
  const open = one => { close(false); one.run ? one.run() : ctx.go(one.href) }
  const theme = value => async () => { try { await prepare('/settings', { theme: value }); await refresh('state') } catch (error) { if (error.code !== 'lost' && error.code !== 'session') notice(`The theme did not change. ${error.message}`, { kind: 'alert' }) } }
  const dark = () => store.state.settings.theme === 'dark' || (store.state.settings.theme === 'system' && matchMedia('(prefers-color-scheme: dark)').matches)

  const find = text => {
    const words = plain(text).split(/\s+/).filter(Boolean)
    const rank = (...fields) => ranked(fields.map(plain))
    const ranked = all => { if (!words.every(word => all.some(field => field.includes(word)))) return 0; return all[0].startsWith(words[0]) ? 3 : words.every(word => all[0].includes(word)) ? 2 : 1 }
    const pick = rows => rows.filter(row => row.rank).sort((a, b) => b.rank - a.rank)
    const commands = [...COMMANDS.map(([name, href, glyph, also]) => ({ name, href, glyph, rank: rank(name, also) })), dark() ? { name: 'Use the light theme', glyph: 'settings', run: theme('light'), rank: rank('Use the light theme', 'switch dark appearance') } : { name: 'Use the dark theme', glyph: 'settings', run: theme('dark'), rank: rank('Use the dark theme', 'switch light appearance') }]
    return [
      ['Ideas', data.ideas.map(item => ({ name: item.title, sub: item.gapLine, from: item.from, aside: STATE(item), href: `/ideas/${encodeURIComponent(item.id)}`, rank: ranked(item.words) })), 6],
      ['Projects', data.projects.map(one => ({ name: one.name, sub: one.root ?? 'GitHub', from: one, href: `/projects/${one.id}`, rank: rank(one.name, one.root) })), 5],
      ['Topics', data.topics.map(one => ({ name: one.name, sub: 'Public reports', from: {}, href: `/discover/${encodeURIComponent(one.name)}`, rank: rank(one.name) })), 5],
      ['Places and commands', [...PLACES.map(([name, href, glyph]) => ({ name, href, glyph, rank: rank(name) })), ...commands], 5]].map(([name, rows, limit]) => { const all = pick(rows); return [name, all.slice(0, limit), all.length] }).filter(([, rows]) => rows.length)
  }
  const draw = () => {
    options = []; list.setAttribute('role', data && !failed ? 'listbox' : 'group')
    if (failed) return put(list, say(failed, { kind: 'alert', title: 'Your library could not be loaded', actions: button('Try again', load) }))
    if (!data) return put(list, h('div.find-wait', waiting('Loading your library')))
    const text = input.value.trim()
    const groups = text ? find(text) : [['Recent', recent.filter(one => one.href !== ctx?.address).slice(0, 4).map(one => ({ ...one, glyph: 'clock' }))], ['Go to', PLACES.map(([name, href, glyph]) => ({ name, href, glyph }))], ['Commands', COMMANDS.slice(0, 3).map(([name, href, glyph]) => ({ name, href, glyph }))]].filter(([, rows]) => rows.length)
    const topic = text.replace(/[^A-Za-z0-9 -]/g, ' ').replace(/\s+/g, ' ').trim().slice(0, 64)
    if (text && !groups.length) groups.push(['Nothing in your library matches', [topic ? { name: `Search public reports for “${topic}”`, sub: 'Fills in the topic. Nothing is sent yet.', glyph: 'topic', href: `/discover?topic=${encodeURIComponent(topic)}` } : { name: 'Search public reports', sub: 'The public search accepts English letters only.', glyph: 'topic', href: '/discover' }]])
    at = 0
    put(list, groups.map(([name, rows, all]) => h('div', { role: 'group', 'aria-label': name }, h('p.label', { 'aria-hidden': 'true' }, name, all > rows.length && `, the first ${rows.length} of ${number(all)}. Type more words to find the rest`), rows.map(one => {
      const place = options.length, item = h('div.hit', { role: 'option', id: `hit-${place}`, 'aria-selected': 'false', onclick: () => open(one), onmousemove: () => mark(place) }, one.from ? badge(one.from) : h('span.hit-mark', icon(one.glyph, 16)), h('span.hit-text', h('span.strong.clip', one.name), one.sub && h('span.small.faint.clip', one.sub)), one.aside && h('span.tag', one.aside))
      options.push({ ...one, item }); return item
    }))))
    status.textContent = text ? groups.map(([name, rows, all]) => `${name}: ${number(all ?? rows.length)}`).join('. ') : ''
    mark(0)
  }
  const mark = place => { options[at]?.item.setAttribute('aria-selected', 'false'); at = place; const one = options[at]; if (!one) return input.removeAttribute('aria-activedescendant'); one.item.setAttribute('aria-selected', 'true'); input.setAttribute('aria-activedescendant', one.item.id); one.item.scrollIntoView({ block: 'nearest' }) }
  const load = async () => { failed = null; draw(); try { await need('library', 'projects', 'schedule'); data = { ideas: store.library.ideas.map(raw => idea(raw, store.library.projects)).map(item => ({ ...item, words: [item.title, item.needLine, item.need, item.audience, item.gap, item.gapLine, item.proposal, item.alternative.name, item.from.topic ?? item.from.name].map(plain) })), projects: store.projects, topics: store.schedule.targets.filter(one => one.kind === 'discover') } } catch (error) { if (error.code === 'lost' || error.code === 'session') return close(false); failed = error.message } if (shown) draw() }
  input.addEventListener('input', () => data && draw())
  node.addEventListener('keydown', event => {
    if (event.isComposing) return
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key]
    if (step && options.length) { event.preventDefault(); mark((at + step + options.length) % options.length) }
    else if (event.key === 'Enter' && event.target === input && options[at]) { event.preventDefault(); open(options[at]) }
  })
  node.addEventListener('cancel', event => { event.preventDefault(); close() })
  node.addEventListener('close', () => shown === node && close())
  node.addEventListener('click', event => { if (event.target === node) close() })
  document.body.append(node); shown = node; node.showModal(); input.focus()
  await load()
}
