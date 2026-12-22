import { h, put, button, back, say, field, waiting, focus, redraw, icon } from '../ui.js'
import { prepare, get } from '../api.js'
import { need, store } from '../state.js'
import { gate, step, RETURN } from '../gates.js'
import { reading, way } from '../reading.js'
import { draft } from '../draft.js'

// The address of the page and the clone button name the same repository. A link with anything more is refused.
const named = text => { const [, owner, name] = text.trim().match(/^(?:(?:https?:\/\/)?(?:www\.)?github\.com\/)?([^/?#]+)\/([^/?#]+?)(?:\.git)?\/?$/i) ?? []; return name ? `${owner}/${name}` : text.trim() }
export const section = 'projects'
export const title = () => 'Add a project'
export const load = async ({ params, query }) => {
  if (params.source && !['folder', 'github'].includes(params.source)) throw Object.assign(new Error(), { status: 404 })
  await need('projects', 'library'); const agents = await get('/agents'); draft.agentReady = agents.some(one => one.added)
  return { source: params.source }
}
export const render = ({ source }, ctx) => {
  const root = h('div.fill')
  let trouble = null, opening = false, checking = false, typed = false
  const path = h('input.input.mono', { type: 'text', autocomplete: 'off', spellcheck: 'false', placeholder: '/home/you/code/project', 'data-keep': 'path' }), repo = h('input.input.mono', { type: 'text', autocomplete: 'off', spellcheck: 'false', placeholder: 'owner/name', 'data-keep': 'repo' })
  const pathField = field('Or type its full path', path), repoField = field('Public repository', repo, 'For example harborlight/tide, or a link to it. Private repositories do not work.')
  const flow = reading(root, ctx, { backTo: 'Add a project', leave: () => { draw(true) }, again: offer => again(offer) })
  // The same place once more. If it is refused now, the reason stands beside its name.
  const again = async offer => {
    if (!offer) return draw(true)
    const [input, place, name] = offer.kind === 'github' ? [repo, repoField, offer.github.repository] : [path, pathField, offer.root]
    try { offer.kind === 'github' ? flow.check(await prepare('/public/github', { repository: name })) : flow.choose({ ...await prepare('/folder', { path: name }), kind: 'folder' }) }
    catch (error) { if (ctx.active()) { trouble = null; draw(true); input.value = name; place.wrong(error.message) } }
  }

  const choose = async () => {
    opening = true; trouble = null; draw()
    try { const offer = await prepare('/folder'); if (!ctx.active()) return; opening = false; if (offer) return flow.choose({ ...offer, kind: 'folder' }); trouble = { text: 'You closed the folder window. Nothing was read.' } }
    catch (error) {
      if (!ctx.active()) return
      opening = false; typed = error.code === 'no_dialog'
      trouble = { dialog_timeout: { title: 'The folder window timed out', text: 'It was open for five minutes. Nothing was read.' }, dialog_open: { title: 'Another folder window is open', text: 'It may be behind this window. Finish there first.' }, no_dialog: { title: 'No folder window on this computer', text: 'NeedHound could not open one. Type the path instead.' } }[error.code] ?? { text: error.message }
    }
    draw(); typed ? path.focus() : focus(root.querySelector('.say'))
  }
  const usePath = async event => {
    event.preventDefault(); const text = path.value.trim()
    if (!text) return pathField.wrong('Type the full path first.')
    pathField.wrong(''); checking = true; draw()
    try { const offer = await prepare('/folder', { path: text }); checking = false; if (ctx.active()) flow.choose({ ...offer, kind: 'folder' }) } catch (error) { checking = false; if (ctx.active()) { draw(); pathField.wrong(error.message) } }
  }
  const useRepo = async event => {
    event.preventDefault()
    try { const offer = await prepare('/public/github', { repository: named(repo.value) }); repoField.wrong(''); flow.check(offer) } catch (error) { repoField.wrong(repo.value.trim() ? error.message : 'Type owner/name first.') }
  }
  const pathForm = h('form.input-line', { onsubmit: usePath }), repoForm = h('form.input-line', { onsubmit: useRepo }, repoField, h('button.btn', { type: 'submit', class: source === 'github' && 'main', 'data-keep': 'use-repo' }, 'Continue'), h('span.small.faint', 'GitHub is not contacted yet.'))
  const draw = first => {
    put(pathForm, pathField, h('button.btn', { type: 'submit', class: typed && 'main', disabled: opening || checking, 'data-keep': 'use-path' }, 'Use this path'), checking && waiting('Checking the folder'))
    const place = (glyph, title, text, ...content) => h('section.card.way', h('header.way-head', h('span.empty-mark', icon(glyph, 20)), h('div', h('h2', title), h('p', text))), content)
    const folder = place('folder', 'A folder on this computer', 'Reads your current files. Nothing goes over the network.', trouble && say(trouble.text, { title: trouble.title, kind: trouble.title ? 'alert' : '' }), h('div.row-btns', opening ? waiting('The folder window is open. It may be behind this window') : button('Choose a folder', choose, { kind: source === 'github' || typed ? '' : 'main', glyph: 'folder' })), pathForm)
    const github = place('repo', 'A public GitHub repository', 'Downloads the files you select, at one exact commit.', repoForm)
    const page = step({ crumb: back('Projects', '/projects'), aside: way(0), title: 'Add a project', note: 'Link one place. Next you choose the files, and nothing is read before that.' }, [source === 'github' ? [github, folder] : [folder, github], h('p.small.faint', 'If you add both a folder and its GitHub repository, they stay two separate projects.')],
      [gate('now', 'Choose where the project is', h('p', 'Nothing is read when you choose.')), gate('later', 'Read the files you select once', h('p', 'Up to four files in the main folder.')), gate('later', 'Share the text you choose', h('p', 'You see the exact text first.')), RETURN()])
    if (first) { put(root, page); scrollTo(0, 0); root.querySelector('h1').focus({ preventScroll: true }) } else redraw(root, page)
  }
  draw(false)
  if (source === 'github') ctx.focus = () => repo.focus()
  return root
}
