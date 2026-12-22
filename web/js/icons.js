// Every icon is inline SVG from this file: 24 by 24, 2 px round strokes.
const NS = 'http://www.w3.org/2000/svg'
const PATHS = {
  check: 'M4.5 12.5 10 18 19.5 7', close: 'M6 6l12 12M18 6 6 18', left: 'M19 12H5M11 6l-6 6 6 6', right: 'M5 12h14M13 6l6 6-6 6',
  up: 'M12 19V5M6 11l6-6 6 6', down: 'M12 5v14M6 13l6 6 6-6', more: 'M6 9.5l6 6 6-6', plus: 'M12 5v14M5 12h14',
  built: 'M12 3.5l7.5 4.2v8.6L12 20.5l-7.5-4.2V7.7zM4.5 7.7 12 12l7.5-4.3M12 12v8.5', bookmark: 'M7 4h10v16l-5-4-5 4z', search: 'M10.5 4a6.5 6.5 0 1 1 0 13a6.5 6.5 0 1 1 0-13M15.5 15.5 20 20',
  settings: 'M4 7h9M19 7h1M4 17h1M11 17h9M16 4.5a2.5 2.5 0 1 1 0 5a2.5 2.5 0 1 1 0-5M8 14.5a2.5 2.5 0 1 1 0 5a2.5 2.5 0 1 1 0-5',
  copy: 'M9 9h11v11H9zM15 9V4H4v11h5', out: 'M8 5H5v14h14v-3M12 4h8v8M20 4l-9 9', undo: 'M4 9h10a5.5 5.5 0 0 1 0 11H8M8 5 4 9l4 4',
  clock: 'M12 4a8 8 0 1 1 0 16a8 8 0 1 1 0-16M12 8v4.5l3 2', stop: 'M7 7h10v10H7z', alert: 'M12 4 21 19.5H3zM12 10v4M12 16.8v.2',
  lock: 'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3', folder: 'M3.5 6h6l2 2.5h9V19h-17z', repo: 'M7 4a2 2 0 1 1 0 4a2 2 0 1 1 0-4M7 16a2 2 0 1 1 0 4a2 2 0 1 1 0-4M17 6a2 2 0 1 1 0 4a2 2 0 1 1 0-4M7 8v8M17 10c0 3-4 3-8 4.5',
  file: 'M6 3.5h8l4 4V20.5H6zM14 3.5v4h4', again: 'M19.5 12a7.5 7.5 0 1 1-2.5-5.6M19.5 4v4h-4', info: 'M12 4a8 8 0 1 1 0 16a8 8 0 1 1 0-16M12 11v5M12 7.8v.2',
  terminal: 'M3.5 5h17v14h-17zM7 9.5l3 2.5-3 2.5M12.5 15h4', trash: 'M5 7h14M9.5 7V4.5h5V7M7 7l1 13h8l1-13', topic: 'M4 5h16v11h-9l-4 3.5V16H4z', idea: 'M4 6h11l5 5-5 5H4zM8 16v5'
}
export const svg = (tag, attributes = {}, ...children) => {
  const node = document.createElementNS(NS, tag)
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, value)
  node.append(...children)
  return node
}
export const icon = (name, size = 20) => svg('svg', { viewBox: '0 0 24 24', width: size, height: size, fill: name.endsWith('!') ? 'currentColor' : 'none', stroke: 'currentColor', 'stroke-width': 2, 'stroke-linecap': 'round', 'stroke-linejoin': 'round', 'aria-hidden': 'true' }, svg('path', { d: PATHS[name.replace('!', '')] }))

// Project shapes. Seven shapes and six colours give 42 different pairs.
const DISCOVER = 'M10 4a6 6 0 1 1 0 12a6 6 0 1 1 0-12'
const SHAPES = ['M10 2.5 17.5 10 10 17.5 2.5 10Z', 'M3.5 7h13v6h-13z', 'M10 3.5 17.5 16h-15z', 'M7.5 3h5v4.5H17v5h-4.5V17h-5v-4.5H3v-5h4.5z', 'M2.5 13.5a7.5 7.5 0 0 1 15 0z', 'M3.5 4h6l6.5 6-6.5 6h-6l5-6z', 'M4.5 4.5h11v11h-11z']
export const COLOURS = 6
export const shape = mark => svg('svg', { viewBox: '0 0 20 20', width: '78%', height: '78%', fill: 'currentColor', 'aria-hidden': 'true' }, svg('path', { d: mark == null ? DISCOVER : SHAPES[mark % SHAPES.length] }))

export const hound = () => svg('svg', { viewBox: '0 0 42 38', width: 38, height: 34, fill: 'none', stroke: 'currentColor', 'stroke-width': 5, 'stroke-linecap': 'round', 'stroke-linejoin': 'round', 'aria-hidden': 'true' },
  svg('path', { d: 'M5 34V15.5Q5 5 15.5 5H18Q23 5 26 9L29 13L35 17M32 27H26Q21 27 21 34' }),
  svg('path', { d: 'M14 6C20.5 9 20 17 18 21.5C16.5 25 11.5 25 10.5 21C9.5 16.5 11.5 11 14 6Z', fill: 'currentColor', stroke: 'none' }),
  svg('circle', { cx: 35.5, cy: 22, r: 5, class: 'hound-nose', 'stroke-width': 3 }))

// Who said it. The same marks are used as nodes on a trail.
export const SAID = { file: 'From your files', repo: 'From the repository', report: 'From a public report', claim: 'Agent’s claim, not checked', you: 'You checked this' }
export const saidMark = kind => kind === 'you' ? icon('check', 14)
  : svg('svg', { viewBox: '0 0 12 12', width: 12, height: 12, 'aria-hidden': 'true' }, svg('circle', { cx: 6, cy: 6, r: kind === 'report' ? 5 : 4.3, fill: kind === 'report' ? 'currentColor' : 'none', stroke: 'currentColor', 'stroke-width': kind === 'report' ? 0 : 2, ...(kind === 'claim' && { 'stroke-dasharray': '2.7 1.8' }) }))

// A gate on the border, seen from above. The lane crosses it only when it is open.
export const gate = (state, back = false) => {
  const lane = back ? 'M90 24H60M36 24H12' : 'M4 24H36M60 24H84', head = back ? 'M20 15 10 24l10 9' : 'M76 15l10 9-10 9'
  const parts = [svg('rect', { x: 40, y: -4, width: 8, height: 56, class: 'gate-bed is-near' }), svg('rect', { x: 48, y: -4, width: 8, height: 56, class: 'gate-bed' })]
  if (state === 'now') parts.push(svg('rect', { x: 32, y: 0, width: 32, height: 48, rx: 9, class: 'gate-now' }))
  if (state === 'open' || state === 'now') parts.push(svg('path', { d: lane, class: 'gate-lane' }), svg('path', { d: head, class: 'gate-lane gate-head' }))
  parts.push(svg('path', { d: state === 'open' ? (back ? 'M48 39 35 33' : 'M48 9l13 6') : 'M48 9v30', class: 'gate-bar' }))
  parts.push(svg('circle', { cx: 48, cy: 8, r: 4.5, class: 'gate-post' }), svg('circle', { cx: 48, cy: 40, r: 4.5, class: 'gate-post' }))
  return svg('svg', { viewBox: '0 0 96 48', width: 96, height: 48, class: `gate-mark is-${state}`, 'aria-hidden': 'true' }, ...parts)
}
