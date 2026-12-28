import { h, put, button, go, page, card, time, facts, say, dialog, field, notice, waiting, focus, redraw } from '../ui.js'
import { get as fetched, prepare, approve, cancel } from '../api.js'
import { need, refresh, store, check } from '../state.js'
import { gate, step } from '../gates.js'
import { removal } from '../removal.js'
import { draft } from '../draft.js'
import { idea, open } from '../model.js'
import { projectHead } from './project.js'
import { every, next as upcoming, list } from '../format.js'

export const section = 'projects'
export const title = data => `Manage ${data.project.name}`
export const place = data => data?.project?.id
export const load = async ({ params, query }) => {
  await need('library', 'projects')
  const project = store.projects.find(one => one.id === params.id); if (!project) throw Object.assign(new Error(), { status: 404, what: 'project' })
  return { project, next: query.get('next'), results: (await fetched(`/projects/${params.id}/results`)).length }
}
export const render = ({ project, next, results }, ctx) => {
  const root = h('div.fill'), home = `/projects/${project.id}`
  const get = () => store.projects.find(one => one.id === project.id)
  const removed = () => { ctx.go('/projects'); notice(`${project.name} was removed. Your files were not touched.`, { keep: true }) }
  const disconnect = () => { let trouble = null
    dialog(`Disconnect ${project.name}?`, (close, draw) => [trouble && say(trouble, { kind: 'alert' }), h('p', 'NeedHound stops its schedule and any open run, and does not read or share this project again.'), h('p', h('span.strong', 'Everything stays: '), 'ideas, decisions, history and the ', project.source === 'github' ? 'repository name' : 'folder path', '. A new read that you approve connects it again.'),
      h('div.row-btns', button('Disconnect', async () => { try { await approve(`${home}/disconnect`); draft.reads.delete(project.id); await refresh('state', 'projects', 'schedule'); close(); draw0(); notice(`${project.name} is disconnected. Its ideas stay.`) } catch (error) { if (error.code === 'not_found') { close(); return ctx.reload() } trouble = error.code === 'busy' ? 'NeedHound is reading this project now. Wait until it ends, then try again.' : error.message; draw(); focus(document.querySelector('dialog .say')) } }, { kind: 'main' }), button('Cancel', () => close(), { kind: 'quiet' }))]) }
  const row = (name, text, control, held) => { if (held) { control = button(control.textContent, null, { disabled: true }) } return h('li', h('div', h('p.strong', name), h('p.soft', text)), control) }
  const draw0 = () => {
    const item = get(), plan = item.schedule, off = item.state === 'disconnected', lost = item.state === 'not_found', folder = item.source === 'folder', ideas = store.library.ideas.map(raw => idea(raw)).filter(one => one.from.id === project.id), busy = item.reading || store.state.run?.target.id === project.id
    put(root, page({ ...projectHead(item, 'settings', { ideas: open(ideas).length, results }), kind: 'is-manage' }, h('div.columns', h('div.column-main',
      lost && folder && say(`NeedHound did not find ${item.root} at the last read. Your ideas are safe.`, { kind: 'alert', title: 'The folder was not found' }),
      lost && !folder && say('GitHub no longer shows this repository. It may be private, renamed or deleted. Your ideas are safe. If it has a new name, add it under that name and the ideas stay.', { kind: 'alert', title: 'The repository was not found' }),
      busy && say(item.reading ? 'NeedHound is reading it now. Changes wait until the read ends. Remove stops it first.' : 'A run is open for this project. Changes wait until it ends. Disconnect and Remove stop it first.', { title: 'This project is busy' }),
      card(off ? 'Connect again' : 'Reading', {}, h('ul.settings',
        row(off ? 'Reconnect' : 'Read again', off ? 'Approve a new read. Schedules stay off until you set one.' : 'Approve one new read of the same files.', go(off ? 'Reconnect' : 'Read again', `${home}?next=files`, { kind: off ? 'main' : '' }), busy),
        !off && row('Files', `You allowed ${list(item.files.map(String)) || 'no files yet'}. You choose again at each read.`, go('Change files', `${home}?next=files`, { keep: 'files' }), busy),
        !off && row('Schedule', plan.mode === 'review_first' ? `${every(plan.hours)}. Results wait for your review.` : 'None. NeedHound reads only when you ask.', go(plan.mode === 'review_first' ? 'Change' : 'Set a schedule', `/schedule/project/${project.id}?set=1`), busy),
        folder && row('Folder', 'If you moved the folder, show the new place. Ideas and history stay.', button('Locate folder', () => locate(), { kind: lost ? 'main' : '' }), busy))),
      card(off ? 'No longer needed' : 'Stop or remove', {}, h('ul.settings',
        !off && row('Disconnect', 'Stop reads, schedules and runs. Ideas, decisions and history stay.', button('Disconnect', disconnect)),
        row('Remove', 'Delete this project and everything NeedHound knows about it. Your files are not touched.', button('Remove project', () => removal('project', project.id, project.name, removed, { disconnect: off ? null : disconnect }), { kind: 'danger' }))))),
      h('aside.column-side', { 'aria-label': 'About this project' }, card('Details', {}, facts([[folder ? 'Folder' : 'Repository', h('span.mono', folder ? item.root : item.repository)], !folder && ['ID', h('span.mono', String(item.repository_id))], !folder && ['Branch', h('span.mono', item.branch)], ['Files', h('span.mono', item.files.join(', ') || 'None yet')], ['Last read', time(item.last_read)], ['Last result', time(item.last_result)], ['Ideas', String(ideas.length)], ['Schedule', plan.mode === 'review_first' ? [every(plan.hours), h('small', 'Next ', time(plan.due, upcoming))] : 'None']]))))))
  }
  // A moved folder. The user compares both places before the project changes.
  const locate = () => {
    let offer = null, state = 'ask', trouble = null
    const input = h('input.input.mono', { type: 'text', autocomplete: 'off', spellcheck: 'false', placeholder: '/home/you/code/project', 'data-keep': 'path' }), path = field('Or type its full path', input)
    const look = async typed => {
      if (typed !== undefined && !typed) return path.wrong('Type the full path.')
      path.wrong(''); state = 'open'; draw()
      try { offer = await prepare(`${home}/locate`, typed ? { path: typed } : {}); state = offer ? 'compare' : 'ask'; trouble = offer ? null : { text: 'You closed the window. Nothing changed.' }; draw(true) }
      catch (error) { state = 'ask'; draw(); typed ? path.wrong(error.message) : (trouble = { text: error.message, kind: 'alert' }, draw(), focus(root.querySelector('.say'))) }
    }
    const use = async () => { try { await approve(`${home}/locate`, { nonce: offer.nonce }); draft.reads.delete(project.id); await refresh('state', 'projects', 'schedule'); state = 'done'; draw(true) } catch (error) { trouble = { text: error.code === 'expired' ? 'This review expired. Nothing changed.' : `Nothing changed. ${error.message}`, kind: 'alert' }; state = 'ask'; offer = null; draw(); focus(root.querySelector('.say')) } }
    const leave = () => { if (offer && state === 'compare') cancel(`${home}/locate`, { nonce: offer.nonce }).catch(() => {}); draw0(); root.querySelector('h1').focus({ preventScroll: true }) }
    const crumb = () => button(h('span.clip', `Manage ${project.name}`), leave, { kind: 'quiet back', glyph: 'left', keep: 'back' })
    const compare = () => {
      const taken = offer.other_project, places = card('Compare the two places', {}, h('div.places-two', h('div', h('p.label', 'Before'), h('p.mono', offer.old)), h('div', h('p.label', 'Now'), h('p.mono', offer.new))))
      if (taken) return step({ crumb: crumb(), title: `This folder belongs to ${taken}`, note: 'One folder can belong to one project only.' }, places,
        [gate('open', 'You chose a folder'), gate('later', `Use it for ${project.name}`, [h('p', `Remove or move ${taken} first, or choose another folder.`), h('div.row-btns', button('Choose another folder', () => { state = 'ask'; offer = null; draw(true) }, { kind: 'main' }))])])
      return step({ crumb: crumb(), title: offer.same ? 'The same folder, in a new place' : 'This is a different folder', note: offer.same ? 'NeedHound recognises it, so your ideas and history stay.' : 'It may be a copy or another project. Decide what it is.' }, places,
        [gate('open', 'You chose a folder', h('p', 'Only its name and place were checked.')), gate('now', offer.same ? 'Use the new place' : `Use it for ${project.name}`, [h('p', offer.same ? 'The schedule stays off until you set it again.' : `${project.name} keeps its ideas, and new reads come from this folder. The schedule stays off.`), h('div.row-btns', button(offer.same ? 'Use the new place' : 'Use this folder instead', use, { kind: 'main' }), !offer.same && go('Add as a new project', '/add'), button('Cancel', leave, { kind: 'quiet' }))]), gate('later', 'Read its files', h('p', 'You approve that as usual.'))])
    }
    const done = item => step({ crumb: crumb(), title: `${item.name} has a new place`, note: 'Ideas, decisions and history are unchanged.' }, card('Saved', {}, facts([['Folder', h('span.mono', item.root)], ['Schedule', 'Off']])),
      [gate('open', 'The new place is saved'), gate('now', 'Read its files', [h('p', 'Approve one read to continue from here.'), h('div.row-btns', go('Read again', `${home}?next=read`, { kind: 'main' }), go('Done for now', home))]), gate('later', 'Set the schedule again')])
    const ask = item => step({ crumb: crumb(), title: `Where is ${project.name} now?`, note: 'Choose the folder in its new place.' }, [trouble && say(trouble.text, { kind: trouble.kind }),
      card('New place', {}, facts([['Last place', h('span.mono', item.root)]]), h('div.card-pad.is-line.stack-5', h('div.row-btns', state === 'open' ? waiting('The folder window is open. It may be behind this window') : button('Choose the folder', () => look(), { kind: 'main', glyph: 'folder' })), h('div.input-line', path, button('Use this path', () => look(input.value.trim()), { disabled: state === 'open' }))))],
      [gate('now', 'Choose the folder', h('p', 'NeedHound checks its place and identity. It reads no files.')), gate('later', 'Use the new place'), gate('later', 'Read its files')])
    const draw = fresh => {
      const view = state === 'compare' ? compare() : state === 'done' ? done(get()) : ask(get())
      if (fresh) { put(root, view); root.querySelector('h1').focus({ preventScroll: true }) } else redraw(root, view)
    }
    draw(true)
  }
  // Nothing else asks for news while NeedHound only reads, so this page does.
  let following = false
  const follow = async () => {
    if (following) return
    following = true
    while (ctx.active() && get()?.reading) { await new Promise(done => setTimeout(done, 1500)); await check() }
    following = false
  }
  ctx.changed = async () => { await refresh('projects', 'library'); if (!get()) return ctx.reload(); if (root.querySelector('.is-manage')) draw0(); follow() }
  draw0(); follow(); if (next === 'locate') locate()
  return root
}
