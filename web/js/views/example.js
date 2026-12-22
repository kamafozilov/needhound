import { h, back, go, facts, said, act } from '../ui.js'
import { get } from '../api.js'
import { need, store } from '../state.js'
import { idea, kindOf } from '../model.js'
import { trail } from './idea.js'
import { river } from './home.js'

export const section = 'home'
export const title = () => 'Example'
export const load = async () => { await need(); return { item: idea(await get('/example')) } }
export const render = ({ item }) => {
  const from = { name: 'Example', mark: null }
  return h('div.map.idea.example', river(), h('div.idea-bar', back('Home', '/'), h('p.example-note', h('span.strong', 'Example.'), ' All names, reports and links are fictional.')),
    trail({ ...item, from }, { signClass: 'is-on', mine: null, body: [h('p.proposal', item.proposal), h('div.record', facts([['Type', kindOf(item)], ['Who has it', item.audience]])),
      h('p.soft', 'Read it from left to right: what people reported, the need they share, the gap in the closest tool, and the idea that could cross it.'),
      h('div.row-btns', go('Improve a project', '/add', { kind: 'main' }), go('Find something new', '/discover', { kind: 'main' }))] }))
}
