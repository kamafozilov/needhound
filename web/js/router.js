// Addresses. Opening, reloading or going back changes nothing and contacts nothing.
const routes = []
export const route = (pattern, view) => routes.push([new RegExp('^' + pattern.replace(/\{(\w+)\}/g, '(?<$1>[^/]+)') + '/?$'), view])
export const match = path => {
  try { for (const [pattern, view] of routes) { const found = pattern.exec(path); if (found) return { view, params: Object.fromEntries(Object.entries(found.groups ?? {}).map(([key, value]) => [key, decodeURIComponent(value)])) } } } catch {}
  return null
}
// The app uses real paths. A page that carries `data-router="hash"` keeps them after a #.
const hash = document.documentElement.dataset.router === 'hash'
export const here = () => new URL(hash ? (location.hash.slice(1) || '/') : location.pathname + location.search, 'http://needhound')
export const href = path => hash ? '#' + path : path
let listener = () => {}, last = here().href
export const onMove = handler => { listener = handler }
export const go = (path, { replace = false, ...detail } = {}) => {
  history[replace ? 'replaceState' : 'pushState'](null, '', href(path))
  last = here().href
  listener(detail)
}
// A jump inside the page, such as Skip to content, keeps the screen and its focus.
addEventListener('popstate', () => { if (here().href !== last) { last = here().href; listener({ back: true }) } })
document.addEventListener('click', event => {
  const link = event.target.closest?.('a[href]')
  if (!link || event.defaultPrevented || event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || link.target || link.hasAttribute('download')) return
  const path = link.getAttribute('href')
  if (path.startsWith('#') && !hash) return
  if (!path.startsWith('/') && !path.startsWith('#/')) return
  event.preventDefault()
  go(path.replace(/^#/, ''), { back: link.classList.contains('back') })
})
