// Start, addresses, keyboard and focus. Each view exports { title, section, load, render, leave }.
import { h, put, button, icon, go as goButton, page, waiting, notice, quietNotice, say, copy, command } from './ui.js'
import { hound } from './icons.js'
import * as side from './side.js'
import { route, match, here, onMove, go } from './router.js'
import { trouble, answers } from './api.js'
import { store, changes, refresh, need, poll } from './state.js'
import { left, now, count } from './format.js'
import { recent } from './draft.js'
import { called } from './gates.js'
import * as home from './views/home.js'
import * as idea from './views/idea.js'
import * as updates from './views/updates.js'
import * as ideas from './views/ideas.js'
import * as projects from './views/projects.js'
import * as project from './views/project.js'
import * as add from './views/add.js'
import * as manage from './views/manage.js'
import * as discover from './views/discover.js'
import * as check from './views/check.js'
import * as schedule from './views/schedule.js'
import * as run from './views/run.js'
import * as agents from './views/agents.js'
import * as activity from './views/activity.js'
import * as settings from './views/settings.js'
import * as welcome from './views/welcome.js'
import * as example from './views/example.js'
import { search } from './views/search.js'

for (const [pattern, view] of [
  ['/', home], ['/welcome', welcome], ['/example', example],
  ['/ideas', ideas], ['/library/{tab}', ideas], ['/ideas/{id}', idea], ['/ideas/{id}/{page}', idea],
  ['/updates', updates], ['/updates/{snapshot}', updates],
  ['/projects', projects], ['/projects/{id}', project], ['/projects/{id}/results/{reference}', project], ['/projects/{id}/manage', manage],
  ['/add', add], ['/add/{source}', add],
  ['/discover', discover], ['/discover/{topic}', discover], ['/discover/{topic}/{reference}', check],
  ['/schedule', schedule], ['/schedule/{kind}/{target}', schedule],
  ['/runs/new', run], ['/runs/{id}', run],
  ['/activity', activity], ['/settings', settings], ['/settings/agents', agents], ['/settings/{page}', settings]
]) route(pattern, view)
const OLD = { '/github': '/add/github', '/folder': '/add/folder', '/library': '/library/saved', '/?for=projects': '/ideas?source=projects', '/?for=new': '/ideas?source=reports' }

const marks = new Map()
let lastRun = null
const main = document.getElementById('main')
let view, ctx, shown, turn = 0
const drawSide = () => side.draw({ section: typeof view?.section === 'function' ? view.section(shown) : view?.section, place: view?.place?.(shown), search: () => search(ctx) })
changes.addEventListener('state', () => { document.documentElement.dataset.theme = store.state.settings.theme; drawSide(); poll(); announceRun() })
changes.addEventListener('version', async event => {
  const { version } = store.state
  await ctx?.changed?.(event.detail)
  try { await need('library', 'projects', 'agents') } catch {}
  drawSide()
  // One of these requests can be the first to see a newer change. The screen hears about that one as well.
  if (store.state.version !== version) changes.dispatchEvent(new CustomEvent('version', { detail: version }))
})
// Any request for the state can be the one that sees the end of a run, also while another screen opens.
const announceRun = () => {
  const { run, last_run: last } = store.state, ended = !run && lastRun
  lastRun = run?.id ?? null
  if (ended && last?.id === ended && last.result && !here().pathname.startsWith('/runs/')) notice(arrived(last), { action: ['Show', () => go(`/runs/${last.id}`)] })
}
const arrived = run => `${called(run)} returned ${run.result.kind === 'ideas' ? count(run.result.ideas.length, 'idea') : 'a result'} for ${run.target.name}.`

// Times that count down are changed in place, once a second.
setInterval(() => { for (const node of document.querySelectorAll('[data-until]')) { const text = left(Number(node.dataset.until) - now()); if (node.textContent !== text) { node.textContent = text; if (text === '0:00') changes.dispatchEvent(new Event('expired')) } }
  for (const node of document.querySelectorAll('[data-ends]')) node.style.width = `${Math.max(0, Math.min(1, (Number(node.dataset.ends) - now()) / Number(node.dataset.whole))) * 100}%` }, 500)

const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches || document.documentElement.dataset.still === 'yes'
let motion
const swap = (paint, moves) => {
  motion?.skipTransition()
  if (!moves || !document.startViewTransition || still() || document.hidden) return paint()
  motion = document.startViewTransition(paint)
  motion.ready.catch(() => {}); motion.finished.catch(() => {})
  return motion.updateCallbackDone
}
const alone = (glyph, title, text, ...actions) => page({ title, kind: 'is-alone' }, h('div.card', h('div.empty', h('span.empty-mark', icon(glyph, 20)), text, h('div.row-btns', actions))))
const lost = what => ({ section: '', title: () => 'Not found', render: () => alone('search', what ? `This ${what} is not in your library` : 'There is nothing at this address', h('p', what ? 'It was removed, or the address is wrong. Removed records cannot be restored.' : 'Check the address, or start again from Home.'), goButton('Go to Home', '/', { kind: 'main' }), what === 'project' && goButton('All projects', '/projects'), what === 'topic' && goButton('Discover', '/discover')) })
const broken = (error, again) => ({ section: view?.section, title: () => 'Could not open', render: () => alone('alert', 'This screen could not open', [say(error.message, { kind: 'alert', title: error.code === 'disk_full' ? 'Your disk is full' : null }), h('p', 'Nothing was changed. The library is in ', h('span.mono', '~/.needhound'), '. The terminal where you started NeedHound may show more.')], button('Try again', again, { kind: 'main' })) })

export const move = async (detail = {}) => {
  const id = ++turn, address = here(), old = OLD[address.pathname] ?? OLD[address.pathname + address.search]
  if (old) return go(old, { replace: true })
  const found = match(address.pathname)
  side.fold()
  if (ctx?.address && main.contains(document.activeElement)) marks.set(ctx.address, document.activeElement.dataset.keep)
  view?.leave?.(ctx); document.querySelectorAll('dialog').forEach(node => node.shut?.())
  if (!detail.stay) quietNotice()
  const next = { address: address.pathname + address.search, params: found?.params ?? {}, query: address.searchParams, back: detail.back, root: main, go, changed: null, keys: {}, focus: null, active: () => id === turn, reload: options => move({ stay: true, ...options }) }
  const wait = setTimeout(() => { if (id === turn) put(main, h('div.page', h('div.page-body', waiting('Opening')))) }, 150)
  let screen = found?.view ?? lost(), data
  try {
    if (!store.state) await refresh('state', 'projects')
    if (address.pathname === '/' && store.state.welcome && !welcome.left && !address.search) { clearTimeout(wait); return go('/welcome', { replace: true }) }
    data = await screen.load?.(next)
  } catch (error) {
    if (error.code === 'lost' || error.code === 'session') { clearTimeout(wait); return }
    if (!error.status) console.error(error)
    screen = error.status === 404 ? lost(error.what ?? 'record') : broken(error, () => move())
  }
  clearTimeout(wait)
  if (id !== turn) return
  const before = view
  await swap(() => {
    view = screen; ctx = next; shown = data
    let page
    try { page = screen.render(data, next) } catch (error) { console.error(error); page = broken({ message: 'Something in this screen failed.' }, () => move()).render() }
    if (id !== turn) return
    put(main, page)
    const name = screen.title(data)
    document.title = `${name}, NeedHound`
    if (found && address.pathname !== '/' && !address.pathname.startsWith('/runs/new') && screen === found.view) { const old = recent.findIndex(one => one.href === next.address); if (old >= 0) recent.splice(old, 1); recent.unshift({ name, href: next.address }); recent.length = Math.min(recent.length, 12) }
    drawSide()
    if (!detail.back) scrollTo(0, 0)
    const mark = detail.back && [...main.querySelectorAll('[data-keep]')].find(node => node.dataset.keep === marks.get(next.address))
    if (next.focus) next.focus()
    else if (mark) { mark.focus({ preventScroll: true }); mark.scrollIntoView({ block: 'center' }) }
    else if (!detail.first && !detail.hold) { const title = main.querySelector('h1'); if (title) { title.tabIndex = -1; title.focus({ preventScroll: true }) } }
  }, before && before !== screen && ['home', 'ideas'].includes(before.section) && screen.section === 'ideas')
  main.dataset.ready = String(id)
  if (!store.library || !store.agents) side.fill()
}
onMove(move)

// A question is answered by a press that was meant for it. The second click of a double click, and Enter that is still
// held down, never reach a control that was not there for the first press.
let press = null
addEventListener('click', event => {
  if (!event.detail) return
  const near = event.target.closest?.('a, button, input, textarea, select, summary, label, dialog'), node = near?.control ?? near, time = performance.now()
  const same = press && (press.node === node || (press.keep && press.keep === node?.dataset.keep))
  if (node && press && !same && time - press.time < 500 && Math.hypot(event.clientX - press.x, event.clientY - press.y) < 8) { press.time = time; event.preventDefault(); event.stopImmediatePropagation(); return }
  press = node && { node, keep: node.dataset.keep, time, x: event.clientX, y: event.clientY }
}, true)
addEventListener('keydown', event => { if (event.repeat && event.key === 'Enter' && !event.target.matches?.('textarea')) { event.preventDefault(); event.stopImmediatePropagation() } }, true)

// A click anywhere in an idea row opens the idea, unless it was on another control or it selected text.
document.addEventListener('click', event => {
  const row = event.target.closest?.('.row'), title = row?.querySelector('.row-title')
  if (!title || event.defaultPrevented || event.target.closest('a, button') || String(getSelection())) return
  const { ctrlKey, metaKey, shiftKey } = event
  title.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ctrlKey, metaKey, shiftKey }))
})

document.addEventListener('keydown', event => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') { event.preventDefault(); return search(ctx) }
  if (event.key === 'Escape') {
    if (side.fold()) return
    if (!document.querySelector('dialog[open]') && !event.target.closest?.('input, textarea')) ctx?.keys?.Escape?.()
  }
})

// NeedHound stopped or restarted. The page under the message keeps what the user typed.
const typed = () => [...document.querySelectorAll('main textarea, main input[type="text"], dialog[open] .field .input')].map(node => node.value.trim()).filter(Boolean).join('\n\n')
let cover
const uncover = () => { const node = cover; cover = null; node?.close(); node?.remove() }
const over = (title, ...parts) => {
  uncover()
  cover = h('dialog', { 'aria-labelledby': 'cover-title' }, h('div.dialog', h('h2', { id: 'cover-title', tabindex: -1 }, title), parts))
  // This message stays until NeedHound answers. Some browsers close a dialog on the second Escape, so it opens again.
  const node = cover
  node.addEventListener('keydown', event => { if (event.key === 'Escape') event.preventDefault() })
  node.addEventListener('cancel', event => event.preventDefault())
  node.addEventListener('close', () => { if (cover === node && node.isConnected) node.showModal() })
  document.body.append(cover); cover.showModal(); cover.querySelector('h2').focus()
}
let quiet = false
trouble.addEventListener('quit', () => {
  quiet = true; quietNotice(); side.away(); document.title = 'NeedHound has stopped'
  put(main, h('div.empty.stopped', h('span.brand-mark', hound(26)), h('h1', { tabindex: -1 }, 'NeedHound has stopped'), h('p', 'You can close this tab. To open it again, run this in a terminal:'), command('needhound')))
  main.querySelector('h1').focus()
})
trouble.addEventListener('lost', () => {
  if (quiet) return
  const text = typed(), port = h('p.small.faint', { role: 'status' })
  over('NeedHound is not running', h('p', 'Your library is safe. Start NeedHound again in a terminal:'), command('needhound'), text && h('p.soft', 'The text you typed is still on this page.'),
    h('div.row-btns', button('Try again', async () => { try { if (!await answers()) trouble.dispatchEvent(new Event('restarted')); else { uncover(); if (text) await refresh('state'); else move({ hold: true }) } } catch { port.textContent = 'Still not running at this address. If the terminal shows another address, open that one.' } }, { kind: 'main' })), port)
})
trouble.addEventListener('restarted', () => {
  const text = typed(), box = text && h('pre.exact', { tabindex: 0 }, text)
  over('NeedHound restarted', h('p', text ? 'This page belongs to the last start. Copy the text you typed, then open the page again.' : 'This page belongs to the last start. Open it again to continue. Nothing was lost.'), box,
    h('div.row-btns', text && button('Copy the text', event => copy(text, event.currentTarget, box), { glyph: 'copy' }), button('Open again', () => location.reload(), { kind: 'main' })))
})
move({ first: true })
