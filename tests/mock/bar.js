// Design only. A small switch between the prototype and the gallery. It is not part of the product.
import { here, href } from '/assets/js/router.js'
const wanted = here().searchParams.get('state')
const bar = document.createElement('p'); bar.className = 'design-bar'
const link = (text, to) => { const node = document.createElement('a'); node.textContent = text; node.setAttribute('href', href(to)); node.addEventListener('click', event => { event.preventDefault(); event.stopPropagation(); if (to === '/?fresh') { try { sessionStorage.clear() } catch {} to = '/' } history.pushState(null, '', href(to)); location.reload() }); return node }
const { states } = await import('./states.js'), at = states.findIndex(one => one.id === wanted)
if (at >= 0) { bar.append(states[at].id + ' ', ...[at > 0 && link('Previous', `/?state=${states[at - 1].id}`), at < states.length - 1 && link('Next', `/?state=${states[at + 1].id}`)].filter(Boolean)) } else bar.append('Prototype ')
bar.append(link('All states', '/gallery'), link('Start again', '/?fresh'))
document.body.append(bar)
