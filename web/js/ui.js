// Shared elements. Text always goes in as text, never as HTML.
import { icon, shape, saidMark, SAID, COLOURS, KINDS } from './icons.js'
import * as f from './format.js'

export const h = (tag, props, ...children) => {
  const [name, ...classes] = tag.split('.')
  const node = document.createElement(name || 'div')
  if (props == null || typeof props !== 'object' || props instanceof Node || Array.isArray(props)) { children.unshift(props); props = {} }
  if (classes.length) node.className = classes.join(' ')
  for (const [key, value] of Object.entries(props)) {
    if (value == null || value === false) continue
    if (key === 'class') node.className += ` ${value}`
    else if (key.startsWith('on')) node.addEventListener(key.slice(2), value)
    else if (key in node && ['checked', 'disabled', 'value', 'hidden', 'indeterminate', 'open', 'inert'].includes(key)) node[key] = value
    else node.setAttribute(key, value === true ? '' : value)
  }
  node.append(...children.flat(9).filter(child => child != null && child !== false && child !== ''))
  return node
}
export const put = (node, ...children) => { node.replaceChildren(...children.flat(9).filter(child => child != null && child !== false && child !== '')); return node }

// While an action is still being saved, pressing the same button again does nothing.
const once = action => { let busy = false; return action && (event => {
  if (busy) return
  const node = event.currentTarget, work = action(event)
  if (!work?.then) return
  busy = true; node.setAttribute('aria-busy', 'true')
  const end = () => { busy = false; node.removeAttribute('aria-busy') }
  return work.then(end, error => { end(); throw error })
}) }
export const MAC = /^Mac/.test(navigator.platform)

// Buttons. `keep` names the control so focus survives a new drawing of the same view.
export const button = (text, onclick, { kind = '', name, glyph, key, keep, ...rest } = {}) =>
  h('button.btn', { type: 'button', class: kind, onclick: once(onclick), 'aria-label': name, title: name && !text ? name : null, 'data-keep': keep ?? name ?? text, ...rest }, glyph && icon(glyph), text, key && h('kbd', { 'aria-hidden': 'true' }, key))
export const go = (text, href, { kind = '', glyph, keep, ...rest } = {}) => h('a.btn', { href, class: kind, 'data-keep': keep ?? href, ...rest }, glyph && icon(glyph), text)
export const link = (text, href, props = {}) => h('a.link', { href, 'data-keep': href, ...props }, text)
export const outside = (text, href) => h('a.link', { href, target: '_blank', rel: 'noopener noreferrer', 'data-keep': href }, text, icon('out', 14), h('span.sr', ' (opens in a new tab)'))
export const act = (text, onclick, props = {}) => h('button.link', { type: 'button', onclick: once(onclick), 'data-keep': text, ...props }, text)
export const back = (text, href) => go(h('span.clip', text), href, { kind: 'quiet back', glyph: 'left', keep: 'back' })

export const time = (value, style = f.when) => value == null ? h('span.faint', 'Never') : h('time', { datetime: f.iso(value), title: f.full(value) }, style(value))
export const badge = (from, big) => h('span.badge', { class: [from.mark == null ? 'cd' : `c${from.mark % COLOURS}`, big && 'big', from.off && 'is-off'].filter(Boolean).join(' '), 'aria-hidden': 'true' }, shape(from.mark))
export const tone = from => from?.mark == null ? 'cd' : `c${from.mark % COLOURS}`
export const said = kind => h('span.said', saidMark(kind), SAID[kind])
export const mark = (text, quote) => {
  const at = quote ? text.indexOf(quote) : -1
  return at < 0 ? [text] : [text.slice(0, at), h('mark', quote), text.slice(at + quote.length)]
}
export const facts = pairs => h('dl.facts', pairs.filter(pair => pair && pair[1] != null).flatMap(([name, value]) => [h('dt', name), h('dd', value)]))
export const counts = pairs => h('dl.counts', pairs.map(([name, value]) => h('div', h('dt', name), h('dd', f.number(value)))))
export const field = (label, input, help, wrong) => {
  const id = input.id || (input.id = 'f' + Math.random().toString(36).slice(2, 8)), error = h('p.wrong', { id: id + '-e', role: 'alert' })
  input.setAttribute('aria-describedby', `${id}-h ${id}-e`)
  const block = h('div.field', h('label.label', { for: id }, label), input, help && h('p.help', { id: id + '-h' }, help), error)
  block.wrong = message => { put(error, message && [icon('alert'), h('span', message)]); message ? input.setAttribute('aria-invalid', 'true') : input.removeAttribute('aria-invalid'); if (message) input.focus() }
  if (wrong) put(error, icon('alert'), h('span', wrong)), input.setAttribute('aria-invalid', 'true')
  input.addEventListener('input', () => { if (error.firstChild) block.wrong('') })
  return block
}
export const say = (text, { kind = '', glyph = kind ? 'alert' : 'info', actions, title } = {}) =>
  h('div.say', { class: kind && `is-${kind}`, tabindex: kind ? -1 : null }, icon(glyph), h('div', title && h('p.strong', title), h('p', text), actions && h('div.row-btns', actions)))
export const seg = (label, items, current, choose) => h('div.seg', { role: 'radiogroup', 'aria-label': label, onkeydown: event => {
  const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key]
  if (!step) return
  event.preventDefault()
  const at = items.findIndex(([value]) => value === current)
  choose(items[(at + step + items.length) % items.length][0])
} }, items.map(([value, text]) => h('button', { type: 'button', role: 'radio', 'aria-checked': String(value === current), tabindex: value === current ? 0 : -1, 'data-keep': `seg-${label}${value === current ? '' : value}`, onclick: () => choose(value) }, text)))
export const tabs = (label, items, current) => h('nav.tabs', { 'aria-label': label }, items.map(([href, text, total]) => h('a', { href, 'aria-current': href === current ? 'page' : null, 'data-keep': href }, text, total > 0 && h('span.count', f.number(total)))))
export const select = (label, items, current, choose) => h('label.select', { class: current !== items[0][0] && 'is-set' }, h('span.sr', label), h('select', { 'data-keep': `select-${label}`, onchange: event => choose(event.target.value) }, items.map(([value, text]) => h('option', { value, selected: value === current }, text))), icon('more'))
export const waiting = text => h('p.busy', { role: 'status' }, text)

// The frame of a screen: the way back, its name, one line about it, its actions and its tabs. The content follows.
export const page = ({ crumb, aside, mark, title, note, acts, tabs: places, kind }, ...content) => h('div.page', { class: kind },
  h('header.page-head', { class: places && 'has-tabs' }, (crumb || aside) && h('div.page-top', crumb ?? h('span'), aside),
    h('div.page-line', h('div.page-name', mark, h('h1', { tabindex: -1 }, title)), acts && h('div.page-acts', acts)), note && h('div.page-note', note), places),
  h('div.page-body', content))
// A panel with a heading. `more` stands on the right of the heading.
export const card = (title, { note, more, foot, kind, level = 'h2' } = {}, ...content) => h('section.card', { class: kind }, h('header.card-head', h(level, title), note != null && h('span.card-note', note), more && h('div.card-more', more)), content, foot && h('footer.card-foot', foot))
export const empty = (glyph, title, text, ...actions) => h('div.empty', glyph && h('span.empty-mark', icon(glyph, 20)), h('h2', title), text && h('p', text), actions.length > 0 && h('div.row-btns', actions))
export const kind = item => { const name = f.KIND_NAMES[item.type]; return h('span.kind', { class: !name && 'faint' }, name && icon(KINDS[item.type], 14), name ?? 'Not recorded') }

// Keep the same control focused when a view is drawn again.
export const redraw = (root, ...children) => {
  const keep = document.activeElement?.dataset?.keep, inside = root.contains(document.activeElement)
  put(root, ...children)
  if (inside) {
    const same = keep && [...root.querySelectorAll('[data-keep]')].find(node => node.dataset.keep === keep && !node.disabled)
    ;(same ?? root.querySelector('h1, h2'))?.focus({ preventScroll: true })
  }
}
export const focus = node => { if (!node) return; if (!node.matches('a, button, input, textarea, select, [tabindex]')) node.tabIndex = -1; node.focus({ preventScroll: true }); node.scrollIntoView({ block: 'nearest' }) }

// Messages. One notice at a time. A notice with an action stays until it is used or closed.
export const announce = text => { const live = document.getElementById('live'); live.textContent = ''; setTimeout(() => { live.textContent = text }, 40) }
let hide
export const notice = (text, { kind = '', glyph = kind ? 'alert' : 'check', action, keep = Boolean(action || kind) } = {}) => {
  clearTimeout(hide)
  const root = document.getElementById('notices'), close = () => put(root)
  put(root, h('div.notice', { class: kind && `is-${kind}` }, icon(glyph), h('p', text), action && button(action[0], () => { close(); action[1]() }), button('', close, { kind: 'icon', glyph: 'close', name: 'Close message' })))
  if (kind) { const alert = document.getElementById('alert'); alert.textContent = ''; alert.textContent = text } else announce(text)
  if (!keep) hide = setTimeout(close, 6000)
}
export const quietNotice = () => put(document.getElementById('notices'))

export const copy = async (text, trigger, source) => {
  const old = [...trigger.childNodes]
  try {
    await navigator.clipboard.writeText(text)
    trigger.style.minWidth = `${trigger.offsetWidth}px`
    put(trigger, icon('check'), 'Copied'); announce('Copied')
    setTimeout(() => put(trigger, ...old), 2000)
  } catch {
    const target = source ?? await copyByHand(text)
    if (target) { getSelection().selectAllChildren(target); target.focus?.() }
    notice(`Your browser blocked copying. The text is selected. Press ${MAC ? 'Command+C' : 'Ctrl+C'}.`, { kind: 'alert' })
  }
}
const copyByHand = text => new Promise(done => {
  const box = h('pre.exact', { tabindex: 0 }, text)
  dialog('Copy the text', close => [box, h('div.row-btns', button('Close', close))])
  done(box)
})

// Dialogs. Focus goes to the title, never to the button that agrees.
export const dialog = (title, build, { onclose, wide } = {}) => {
  const opener = document.activeElement, node = h('dialog', { 'aria-labelledby': 'dialog-title', class: wide && 'is-wide' })
  let open = true
  const close = value => { if (!open) return; open = false; node.close(); node.remove(); onclose?.(value); if (opener?.isConnected) opener.focus({ preventScroll: true }) }
  const heading = h('h2', { id: 'dialog-title', tabindex: -1 }, title), body = h('div.dialog')
  const draw = () => put(body, heading, build(close, draw))
  draw()
  node.append(body)
  node.addEventListener('cancel', event => { event.preventDefault(); close() })
  node.addEventListener('close', () => close())
  node.addEventListener('click', event => { if (event.target === node) close() })
  document.body.append(node)
  node.showModal()
  heading.focus()
  node.shut = close
  return node
}
// One command with its copy button. The text can always be selected by hand.
export const command = text => { const code = h('code.exact.is-line', { tabindex: 0 }, text); return h('div.command', code, button('Copy', event => copy(text, event.currentTarget, code), { glyph: 'copy' })) }
export { icon }
