// One copy of the shared data. After a write, load the affected copy again.
import { get } from './api.js'
import { setClock } from './format.js'

const PATHS = { state: '/state', library: '/library', projects: '/projects', schedule: '/public/schedule', agents: '/agents' }
export const store = { state: null, library: null, projects: null, schedule: null, agents: null }
export const changes = new EventTarget()
const seen = {}

export const refresh = async (...names) => {
  await Promise.all(names.map(async name => {
    store[name] = await get(PATHS[name])
    if (name === 'state') setClock(store.state.now)
    seen[name] = store.state?.version
  }))
  if (names.includes('state')) changes.dispatchEvent(new Event('state'))
  return store
}
// Shared data that is still current is not asked for twice.
export const need = async (...names) => {
  await refresh('state')
  const old = names.filter(name => !store[name] || seen[name] !== store.state.version)
  if (old.length) await refresh(...old)
  return store
}
export const busy = () => Boolean(store.state && (store.state.run || store.state.collecting.length || store.state.runner.active))

let timer
export const poll = () => {
  clearTimeout(timer)
  if (document.hidden || !busy()) return
  timer = setTimeout(check, 2000)
}
export const check = async () => {
  const before = store.state?.version
  try { await refresh('state') } catch { return }
  if (store.state.version !== before) changes.dispatchEvent(new CustomEvent('version', { detail: before }))
  poll()
}
document.addEventListener('visibilitychange', () => { if (!document.hidden) check() })
addEventListener('focus', () => { if (store.state) check() })
