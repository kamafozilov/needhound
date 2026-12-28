// Design only. Every numbered state with a link that opens it.
import { h, put } from '/assets/js/ui.js'
import { href } from '/assets/js/router.js'
import { states, TERMINAL } from './states.js'
const main = document.getElementById('main'), top = document.getElementById('top')
const go = to => event => { event.preventDefault(); event.stopPropagation(); history.pushState(null, '', href(to)); location.reload() }
const groups = [...Map.groupBy(states, one => one.surface)]
put(top, h('p.brand', 'All states'), h('div.push', h('a.btn', { href: href('/'), onclick: go('/') }, 'Open the prototype')))
put(main, h('div.plain', h('div.head', h('h1', `${states.length} states on ${groups.length} surfaces`), h('p.lead', 'The numbers are the ones in section 4 of the contract. A number with x is an extra case. Everything here is fictional and nothing leaves this page.')),
  h('div.gallery', groups.map(([name, list]) => h('section', h('h2', name), h('ul', list.map(one => h('li', h('a', { href: href(`/?state=${one.id}`), onclick: go(`/?state=${one.id}`) }, h('span.nums', one.id), h('span', one.title))))))), h('section', h('h2', `${TERMINAL[0]} ${TERMINAL[1]}`), h('p.soft', TERMINAL[2])))))
document.title = 'All states, NeedHound'; main.dataset.ready = '1'
