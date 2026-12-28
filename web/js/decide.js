// One decision per idea, everywhere. Buttons may show it at once and go back on an error.
import { prepare } from './api.js'
import { refresh, store } from './state.js'
import { idea } from './model.js'
import { notice } from './ui.js'

const fresh = id => { const raw = store.library.ideas.find(item => item.id === id); return raw && idea(raw, store.library.projects) }
export const decide = async (item, action, again) => {
  try {
    await prepare(`/library/${encodeURIComponent(item.id)}`, { revision: item.revision, version: item.version, action })
  } catch (error) {
    if (error.code === 'lost' || error.code === 'session') return { error }
    if (error.code === 'stale') {
      await refresh('state', 'library')
      notice('This idea changed in another window. It now shows the latest decision. Choose again if you still want to change it.', { kind: 'alert' })
      return { error, item: fresh(item.id) }
    }
    notice(`Your decision was not saved. ${error.message.replace(' Nothing was saved.', '')}`, { kind: 'alert', action: error.status !== 404 && ['Try again', again] })
    return { error }
  }
  try { await refresh('state', 'library') } catch (error) {
    if (error.code !== 'lost' && error.code !== 'session') notice(`Your decision was saved, but this screen could not load it. ${error.message}`, { kind: 'alert' })
    return { error }
  }
  return { item: fresh(item.id) }
}
export { fresh }
