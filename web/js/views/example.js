import { h, go, back, kind, page, say } from '../ui.js'
import { get } from '../api.js'
import { need } from '../state.js'
import { idea } from '../model.js'
import { story } from './idea.js'

export const section = 'home'
export const title = () => 'Example'
export const load = async () => { await need(); return { item: idea(await get('/example')) } }
export const render = ({ item }) => page({ crumb: back('Home', '/'), title: item.title, note: [kind(item), h('span', 'Example')], acts: [go('Search public reports', '/discover', { glyph: 'discover' }), go('Add a project', '/add', { kind: 'main', glyph: 'plus' })] },
  say('All names, reports and links are fictional.', { title: 'Example' }), story(item, { mine: null, side: null }))
