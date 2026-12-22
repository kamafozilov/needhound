import { h, put, button, go, page, card, time, facts, say, dialog, field, notice, waiting, focus, redraw } from '../ui.js'
import { get as fetched, prepare, approve, cancel } from '../api.js'
import { need, refresh, store } from '../state.js'
import { gate, crossing } from '../gates.js'
import { removal } from '../removal.js'
import { idea, open } from '../model.js'
import { projectHead } from './project.js'
import { placeOf } from './projects.js'
import { every, next as upcoming, count, list } from '../format.js'

export const section = 'projects'
export const title = data => `Manage ${data.project.name}`
export const place = data => data?.project?.id
export const load = async ({ params, query }) => {
  await need('library', 'projects', 'schedule')
  const project = store.projects.find(one => one.id === params.id); if (!project) throw Object.assign(new Error(), { status: 404, what: 'project' })
  return { project, next: query.get('next'), results: (await fetched(`/projects/${params.id}/results`)).length }
}
export const render = ({ project, next, results }, ctx) => {
  const root = h('div.fill'), home = `/projects/${project.id}`
  const get = () => store.projects.find(one => one.id === project.id)
  const removed = () => { ctx.go('/projects'); notice(`${project.name} was removed. Your files were not touched.`, { keep: true }) }
  const disconnect = () => { let trouble = null
    dialog(`Disconnect ${project.name}?`, (close, draw) => [trouble && say(trouble, { kind: 'alert' }), h('p', 'NeedHound stops its schedule and any open run, and does not read or share this project again.'), h('p', h('span.strong', 'Everything stays: '), 'ideas, decisions, history and the ', project.source === 'github' ? 'repository name' : 'folder path', '. A new read that you approve connects it again.'),
      h('div.row-btns', button('Disconnect', async () => { try { await approve(`${home}/disconnect`); await refresh('state', 'projects', 'schedule'); close(); draw0(); notice(`${project.name} is disconnected. Its ideas stay.`) } catch (error) { trouble = error.code === 'busy' ? 'NeedHound is reading this project now. Wait until it ends, then try again.' : error.message; draw(); focus(document.querySelector('dialog .say')) } }, { kind: 'main' }), button('Cancel', () => close(), { kind: 'quiet' }))]) }
  const row = (name, text, control, held) => { if (held) { control = button(control.textContent, null, { disabled: true }) } return h('li', h('div', h('p.strong', name), h('p.soft', text)), control) }
  const draw0 = () => {
    const item = get(), target = store.schedule.targets.find(one => one.target === project.id), plan = target.schedule, off = item.state === 'disconnected', lost = item.state === 'not_found', folder = item.source === 'folder', ideas = store.library.ideas.map(raw => idea(raw, store.library.projects)).filter(one => one.from.id === project.id), busy = plan.running || store.state.run?.target.id === project.id
    put(root, page({ ...projectHead(item, 'settings', { ideas: open(ideas).length, results }), kind: 'is-manage' }, h('div.columns', h('div.column-main',
      lost && say(`NeedHound did not find ${item.root} at the last read. Your ideas are safe.`, { kind: 'alert', title: 'The folder was not found' }),
      item.gone && say('GitHub no longer shows this repository. It may be private, renamed or deleted. Your ideas are safe.', { kind: 'alert', title: 'The repository was not found' }),
      busy && say('A read or a run is open for this project. Changes wait until it ends. Disconnect and Remove stop it first.', { title: 'This project is busy' }),
      h('ul.settings',
        row(off ? 'Reconnect' : 'Read again', off ? 'Approve a new read. Schedules stay off until you set one.' : 'Approve one new read of the same files.', go(off ? 'Reconnect' : 'Read again', `${home}?next=read`, { kind: off ? 'main' : '' }), busy),
        !off && row('Files', `You allowed ${list(item.files.map(String)) || 'no files yet'}. You choose again at each read.`, go('Change files', `${home}?next=read`, { keep: 'files' }), busy),
        !off && row('Schedule', plan.mode === 'review_first' ? `${every(plan.hours)}. Results wait for your review.` : 'None. NeedHound reads only when you ask.', go(plan.mode === 'review_first' ? 'Change' : 'Set a schedule', `/schedule/project/${project.id}?set=1`), busy),
        folder && row('Folder', 'If you moved the folder, show the new place. Ideas and history stay.', button('Locate folder', () => locate(), { kind: lost ? 'main' : '' }), busy),
        !off && row('Disconnect', 'Stop reads, schedules and runs. Ideas, decisions and history stay.', button('Disconnect', disconnect)),
        row('Remove', 'Delete this project and everything NeedHound knows about it. Your files are not touched.', button('Remove project', () => removal('project', project.id, project.name, removed, { disconnect: off ? null : disconnect }), { kind: 'danger' })))),
      h('div.column-side', card('Details', {}, facts([[folder ? 'Folder' : 'Repository', h('span.mono', folder ? item.root : item.repository)], !folder && ['ID', h('span.mono', String(item.repository_id))], !folder && ['Branch', h('span.mono', item.branch)], ['Files', h('span.mono', item.files.join(', ') || 'None yet')], ['Last read', time(item.last_read)], ['Last result', time(item.last_result)], ['Ideas', String(ideas.length)], ['Schedule', plan.mode === 'review_first' ? [every(plan.hours), h('small', 'Next ', time(plan.due, upcoming))] : 'None']]))))))
  }
  // A moved folder. The user compares both places before the project changes.
  const locate = () => {
    let offer = null, state = 'ask', trouble = null
    const input = h('input.input.mono', { type: 'text', autocomplete: 'off', spellcheck: 'false', 'data-keep': 'path' }), path = field('Or type its full path', input)
    const look = async typed => {
      if (typed !== undefined && !typed) return path.wrong('Type the full path.')
      path.wrong(''); state = 'open'; draw()
      try { offer = await prepare(`${home}/locate`, typed ? { path: typed } : {}); state = offer ? 'compare' : 'ask'; if (!offer) trouble = 'You closed the window. Nothing changed.'; draw(true) }
      catch (error) { state = 'ask'; draw(); typed ? path.wrong(error.message) : (trouble = error.message, draw(), focus(root.querySelector('.say'))) }
    }
    const use = async () => { try { await approve(`${home}/locate`, { nonce: offer.nonce }); await refresh('state', 'projects', 'schedule'); state = 'done'; draw(true) } catch (error) { trouble = error.code === 'expired' ? 'This review expired. Nothing changed.' : `Nothing changed. ${error.message}`; state = 'ask'; offer = null; draw(); focus(root.querySelector('.say')) } }
    const leave = () => { if (offer && state === 'compare') cancel(`${home}/locate`, { nonce: offer.nonce }).catch(() => {}); draw0(); root.querySelector('h1').focus({ preventScroll: true }) }
    const top = () => button(`Manage ${project.name}`, leave, { kind: 'quiet back', glyph: 'left' })
    const draw = fresh => {
      const item = get(), taken = offer?.other_project
      const page = state === 'compare' ? crossing([top(), h('div.side-head', h('h1', { tabindex: -1 }, taken ? `This folder belongs to ${taken}` : offer.same ? 'The same folder, in a new place' : 'This is a different folder'), h('p.lead', taken ? 'One folder can belong to one project only.' : offer.same ? 'NeedHound recognises it, so your ideas and history stay.' : 'It may be a copy or another project. Decide what it is.')),
          h('div.panel', facts([['Before', h('span.mono', offer.old)], ['Now', h('span.mono', offer.new)]]))],
        taken ? [gate('open', 'You chose a folder'), gate('later', `Use it for ${project.name}`, [h('p', `Remove or move ${taken} first, or choose another folder.`), h('div.row-btns', button('Choose another folder', () => { state = 'ask'; offer = null; draw(true) }, { kind: 'main' }))])]
          : [gate('open', 'You chose a folder', h('p.soft', 'Only its name and place were checked.')), gate('now', offer.same ? 'Use the new place' : `Use it for ${project.name}`, [h('p', offer.same ? 'The schedule stays off until you set it again.' : `${project.name} keeps its ideas, and new reads come from this folder. The schedule stays off.`), h('div.row-btns', button(offer.same ? 'Use the new place' : 'Use this folder instead', use, { kind: 'main' }), !offer.same && go('Add as a new project', '/add'), button('Cancel', leave, { kind: 'quiet' }))]), gate('later', 'Read its files', h('p', 'You approve that as usual.'))])
        : state === 'done' ? crossing([top(), h('div.side-head', h('h1', { tabindex: -1 }, `${project.name} has a new place`), h('p.lead', 'Ideas, decisions and history are unchanged.')), h('div.panel', facts([['Folder', h('span.mono', item.root)], ['Schedule', 'Off']]))], [gate('open', 'The new place is saved'), gate('now', 'Read its files', [h('p', 'Approve one read to continue from here.'), h('div.row-btns', go('Read again', `${home}?next=read`, { kind: 'main' }), go('Done for now', home))]), gate('later', 'Set the schedule again')])
        : crossing([top(), h('div.side-head', h('h1', { tabindex: -1 }, `Where is ${project.name} now?`), h('p.lead', 'Choose the folder in its new place.')), trouble && say(trouble), h('div.panel', facts([['Last place', h('span.mono', item.root)]])), h('div.row-btns', state === 'open' ? waiting('The folder window is open. It may be behind this window') : button('Choose the folder', () => look(), { kind: 'main' })), path, h('div.row-btns', button('Use this path', () => look(input.value.trim()), { disabled: state === 'open' }))], [gate('now', 'Choose the folder', h('p', 'NeedHound checks its place and identity. It reads no files.')), gate('later', 'Use the new place'), gate('later', 'Read its files')])
      if (fresh) { put(root, page); root.querySelector('h1').focus({ preventScroll: true }) } else redraw(root, page)
    }
    draw(true)
  }
  ctx.changed = async () => { await refresh('projects', 'schedule'); if (!get()) return ctx.reload(); if (root.querySelector('.is-manage')) draw0() }
  draw0(); if (next === 'locate') locate()
  return root
}
