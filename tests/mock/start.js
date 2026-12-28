// Design only. Installs the mock server, then starts the same app that ships.
import { install, fresh, setDb, onSave, db, now } from './server.js'
import { here, href } from '/assets/js/router.js'
install()
// A design page never starts a program. The app does, after the person presses the share button.
globalThis.navigation?.addEventListener('navigate', event => { if (event.destination.url.startsWith('claude-cli:') && event.cancelable) event.preventDefault() })
const KEY = 'needhound-design', root = document.documentElement, wanted = here().searchParams.get('state')
if (here().pathname === '/gallery') await import('./gallery.js')
else {
  let state
  if (wanted) {
    state = (await import('./states.js')).states.find(one => one.id === wanted)
    if (state) {
      root.dataset.busy = 'yes'; root.dataset.still = 'yes'
      const next = fresh(); next.auto = false; next.t = now(); setDb(next); state.setup?.(next)
      history.replaceState(null, '', href(`${state.path}${state.path.includes('?') ? '&' : '?'}state=${wanted}`))
      await state.before?.(next)
    }
  } else {
    try { const saved = JSON.parse(sessionStorage.getItem(KEY)); if (saved) setDb({ ...fresh(), ...saved, faults: [] }) } catch {}
    onSave(() => { try { sessionStorage.setItem(KEY, JSON.stringify({ ...db, faults: [] })) } catch {} })
  }
  await import('/assets/js/main.js')
  if (state) {
    const ready = () => document.getElementById('main').dataset.ready
    for (let i = 0; i < 200 && !ready(); i++) await new Promise(done => setTimeout(done, 20))
    try { await state.act?.(db) } catch (error) { console.error(`${state.id}: ${error.message}`) }
    root.dataset.busy = 'no'
  }
  import('./bar.js')
}
