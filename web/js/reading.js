// One approved read of a folder or a public repository: check, choose files, read, see what was found.
// Adding a project, reading it again and reconnecting all use these steps.
import { h, put, button, go, link, icon, say, facts, focus, redraw, waiting, time } from './ui.js'
import { prepare, approve, cancel } from './api.js'
import { refresh, store } from './state.js'
import { draft } from './draft.js'
import { gate, crossing, RETURN } from './gates.js'
import { size, count, at, now, list } from './format.js'

const SHARE = () => gate('later', 'Share the text you choose', h('p', 'You see the exact text first.'))
const last = name => name.split('/').filter(Boolean).pop()
const same = (one, other) => one?.toLowerCase() === other?.toLowerCase()
const HEADINGS = 12
// Why a read did not happen, or why nothing was kept from it.
const refusal = (error, { folder, known, project }) => {
  if (error.code === 'expired' || error.code === 'used') return { title: 'This review expired', text: 'Nothing was read.' }
  if (error.code === 'stale' && error.field === 'files') return { title: 'The files changed', text: 'They are different from what you see here. Nothing was read.' }
  if (error.code === 'stale') return { title: 'This page is out of date', text: `The ${folder ? 'folder' : 'repository'} was opened or read again, here or in another window. Nothing was read now.` }
  if (error.code === 'pending_review') return { title: 'A scheduled read is waiting', text: 'Review it first. Nothing was read now.', to: `/schedule/project/${project}` }
  if (error.code === 'busy') return { title: 'This project is being read', text: 'Wait until that read ends, then try again.' }
  if (error.code === 'lost') return { title: 'NeedHound stopped', text: 'The files may have been read before it stopped. Nothing was shared.' }
  if (['local', 'disk_full'].includes(error.code)) return { title: 'The read was not saved', text: error.message }
  return { title: folder ? 'Nothing was read' : 'The download failed', text: folder ? error.message : `${error.message} ${known ? 'Nothing was changed.' : 'The repository was not linked.'}` }
}
export const live = id => { const read = draft.reads.get(id); return read && read.expires > now() ? read : null }

export const reading = (root, ctx, { leave, backTo, again }) => {
  const show = (...parts) => { put(root, crossing(...parts)); scrollTo(0, 0); root.querySelector('h1')?.focus({ preventScroll: true }) }
  const top = () => button(h('span.clip', backTo), () => leave(), { kind: 'quiet back', glyph: 'left', keep: 'back' })

  // GitHub, step 1. The name and the service, before any contact.
  const check = first => {
    let offer = first, trouble = null, working = false
    const known = store.projects.find(one => one.repository && same(one.repository, offer.repository))
    const renew = async () => { try { offer = await prepare('/public/github', { repository: offer.repository }); trouble = null } catch (error) { trouble = { text: error.message } } draw() }
    const contact = async () => {
      working = true; draw()
      try { const answer = await approve('/public/github', offer); if (ctx.active()) return choose({ ...answer, kind: 'github' }) }
      catch (error) {
        if (!ctx.active()) return
        trouble = error.code === 'expired' || error.code === 'used' ? { title: 'This review expired', text: 'Nothing was sent.' } : { title: { repository_not_public: 'Not found on GitHub', github_limit: 'GitHub’s hourly limit is reached', github_unavailable: 'GitHub cannot be reached', github_invalid: 'NeedHound cannot use this repository' }[error.code], text: error.message }
      }
      working = false; draw(); focus(root.querySelector('.say.is-alert'))
    }
    const draw = first => {
      const page = [[top(), h('div.side-head', h('h1', { tabindex: -1 }, known ? `Check ${offer.repository} again` : `Check ${offer.repository}`), h('p.lead', 'NeedHound asks GitHub which files this public repository has.')),
        trouble && say(trouble.text, { kind: 'alert', title: trouble.title, actions: [button('Try again', renew), button('Change the name', () => leave(), { kind: 'quiet' })] }),
        h('div.panel', facts([['Repository', h('span.mono', offer.repository)], ['Service', h('span.mono', 'api.github.com')], ['GitHub sees', 'Your IP address and the repository name'], ['Sign-in', 'None. Private repositories do not work'], ['File contents', 'Not downloaded in this step']]))],
      [known && gate('open', 'This repository is linked', h('p.soft', known.last_read ? ['Last read ', time(known.last_read, at), '.'] : 'Not read yet.')),
        gate('now', 'Contact GitHub once', [h('p', 'It takes up to 30 seconds.'), h('div.row-btns', working ? waiting('Checking') : [button('Check repository', contact, { kind: 'main', disabled: Boolean(trouble) }), button('Cancel', () => { cancel('/public/github', offer).catch(() => {}); leave() }, { kind: 'quiet' })])]),
        gate('later', 'Download the files you select'), SHARE(), RETURN()]]
      first ? show(...page) : redraw(root, crossing(...page))
    }
    draw(true)
  }

  // Step 2 for both: the exact place and the files. No contents have been read.
  const choose = async first => {
    // Another window may have linked it since this page was loaded.
    if (first.project_id && !store.projects.some(one => one.id === first.project_id)) await refresh('projects')
    const offer = first, folder = offer.kind !== 'github', known = store.projects.find(one => one.id === offer.project_id), name = known?.name ?? (folder ? last(offer.root) : offer.github.repository)
    const usable = offer.sources.filter(one => !one.unavailable), picked = new Set(usable.map(one => one.name).filter(file => (offer.files ?? known?.files ?? []).includes(file)))
    const twin = store.projects.find(one => one.id !== known?.id && one.source !== (folder ? 'folder' : 'github') && same(last(one.name), last(name)))
    const absent = offer.sources.every(one => /^Not in this/.test(one.unavailable))
    let trouble = null, working = false
    const read = async () => {
      if (!picked.size) { trouble = { text: 'Select at least one file.', soft: true }; draw(); return focus(root.querySelector('.say')) }
      working = true; trouble = null; draw()
      const files = offer.sources.map(one => one.name).filter(file => picked.has(file))
      try {
        const answer = folder ? await approve('/folder', { nonce: offer.nonce, files }) : await approve('/public/github/files', { repository: offer.github.repository, nonce: offer.nonce, commit: offer.github.commit, files })
        await refresh('state', 'projects', 'schedule').catch(() => {})
        if (answer.project_id) draft.reads.set(answer.project_id, { read: answer.read, items: answer.items, expires: answer.expires, files: answer.snapshot.used, at: now() })
        if (ctx.active()) found(answer, { folder, known, name })
      } catch (error) {
        if (!ctx.active()) return
        working = false
        trouble = refusal(error, { folder, known, project: offer.project_id })
        draw(); focus(root.querySelector('.say.is-alert'))
      }
    }
    const draw = first => {
      const row = one => { const off = Boolean(one.unavailable); return h('li', h('label.tick', { class: off && 'is-off' }, h('input.box', { type: 'checkbox', checked: picked.has(one.name), disabled: off || working, 'data-keep': one.name, onchange: event => { event.target.checked ? picked.add(one.name) : picked.delete(one.name); trouble = null; draw() } }), h('span.strong.mono', one.name), h('span.aside', off ? one.unavailable : size(one.size)))) }
      const page = [[top(), h('div.side-head', h('h1', { tabindex: -1 }, usable.length ? known ? `${known.state === 'disconnected' ? 'Reconnect' : 'Read'} ${name}${known.state === 'disconnected' ? '' : ' again'}` : `What may NeedHound read in ${last(name)}?` : `Nothing to read in ${last(name)}`), h('p.lead', usable.length ? `${known ? 'Nothing is read until you agree.' : 'Nothing has been read yet.'} NeedHound can read only these four files, and only the ones you select.` : `NeedHound reads README.md, Cargo.toml, package.json and pyproject.toml. This ${folder ? 'folder' : 'repository'} has none of them${absent ? '' : ' that it can use'}.`)),
        trouble && !trouble.soft && say(trouble.text, { kind: 'alert', title: trouble.title, actions: trouble.to ? go('Review it', trouble.to) : button('Look again', () => again(offer)) }),
        offer.renamed && say(`It was called ${offer.renamed} when you linked it. The repository ID is the same, so your ideas stay.`, { title: 'This repository has a new name' }),
        twin && !known && say(`You already linked ${twin.name} ${twin.source === 'github' ? 'from GitHub' : 'as a folder'}. A folder and its GitHub repository stay separate projects.`, { title: 'Same name, different place' }),
        h('div.panel', facts(folder ? [['Folder', h('span.mono', offer.root)], ['Ignore rules', h('span.mono', offer.rules.map(rule => rule.name + (rule.unavailable ? ' (not readable)' : '')).join(', ') || 'None')], ['Contents', 'Your current files, with edits that are not in Git yet'], ['Network', 'None. The files stay on this computer']]
          : [['Repository', h('span.mono', offer.github.repository)], ['Repository ID', h('span.mono', offer.github.repository_id)], ['Branch, commit', h('span.mono', `${offer.branch}, ${offer.github.commit.slice(0, 7)}`)], ['GitHub sees', 'Your IP address and the file names']])),
        !absent && h('div.sheet.is-short', h('div.group', icon('file', 18), h('span', 'Files'), usable.length > 0 && h('span.push', button(picked.size === usable.length ? 'Clear' : 'Select all', () => { picked.size === usable.length ? picked.clear() : usable.forEach(one => picked.add(one.name)); trouble = null; draw() }, { kind: 'slim quiet', keep: 'all' }))), h('ul.ticks', offer.sources.map(row)))],
      [gate('open', folder ? known ? known.state === 'disconnected' ? 'This folder was linked' : 'This folder is linked' : 'You chose this folder' : 'You contacted GitHub', h('p.soft', folder ? 'Only its file names were checked. ' : 'It answered with the file list. ', known && link(`Open ${known.name}`, `/projects/${known.id}`))),
        usable.length ? gate('now', folder ? 'Read these files once' : 'Download these files once', [h('p', picked.size ? `${list([...picked])}. ` : '', known ? known.state === 'disconnected' ? 'This read connects the project again.' : 'This read replaces the last one.' : 'NeedHound also links the project, so it can show its ideas and history.'), trouble?.soft && say(trouble.text),
          h('div.row-btns', working ? waiting(folder ? 'Reading' : 'Downloading') : [button(known ? 'Read' : 'Link and read', read, { kind: 'main', 'aria-disabled': String(!picked.size), disabled: Boolean(trouble && !trouble.soft), keep: 'read' }), button('Cancel', () => { cancel(folder ? '/folder' : '/public/github', { nonce: offer.nonce, ...(!folder && { repository: offer.github.repository }) }).catch(() => {}); leave() }, { kind: 'quiet' })])])
          : gate('later', 'Read files', h('div.row-btns', button('Choose another place', () => leave(), { kind: 'main' }))), SHARE(), RETURN()]]
      first ? show(...page) : redraw(root, crossing(...page))
    }
    draw(true)
  }

  // Step 3. What was used, what was skipped, and that nothing was shared.
  const found = (answer, { folder, known, name }) => {
    const { used, skipped } = answer.snapshot, id = answer.project_id, agent = draft.agentReady
    const skips = skipped.length > 0 && h('section', h('h2.label', 'Not used'), h('ul.dots', skipped.map(line => h('li', line.replace(/: ./, letter => letter.toLowerCase())))))
    if (!id) return show([top(), h('div.side-head', h('h1', { tabindex: -1 }, 'No file could be used'), h('p.lead', known ? `${name} stays as it was. This read was not kept.` : `${last(name)} was not linked, and nothing was saved.`)), h('div.panel', skips)], [gate('open', 'You allowed one read'), gate('later', 'Choose the text', h('div.row-btns', button('Choose other files', () => again(), { kind: 'main' }))), SHARE(), RETURN()])
    const parts = used.map(file => { const mine = answer.items.filter(one => one.file === file), names = [...new Set(mine.map(one => one.heading))], shut = mine.filter(one => one.state === 'secret' || one.state === 'unavailable').length; return h('li', h('div.tick.is-fixed', icon('file', 20), h('span.strong.mono', file), h('span.aside', count(mine.length, 'item')), h('span.more-text', names.length > HEADINGS + 1 ? `${names.slice(0, HEADINGS).join(', ')} and ${names.length - HEADINGS} more headings` : names.join(', ')), shut > 0 && h('span.more-text', `${count(shut, 'item')} cannot be chosen, because of a possible secret or hidden characters.`))) })
    show([top(), h('div.side-head', h('h1', { tabindex: -1 }, `${count(answer.items.length, 'item')} found in ${last(name)}`), h('p.lead', 'The text is in memory for 30 minutes. Nothing was shared.')), h('div.sheet.is-short', h('ul.ticks', parts)), skips],
      [gate('open', known ? 'You allowed one read' : 'You linked and read it', h('p.soft', `${list(used)}, just now.`)),
        answer.recorded ? gate('now', 'You have a result for this text', [h('p', 'Nothing changed since your agent last looked at it.'), h('div.row-btns', go('Open that result', `/projects/${id}/results/${answer.recorded}`, { kind: 'main' }), go('Choose other items', `/runs/new?project=${id}`))])
          : gate('now', 'Choose what your agent may read', [h('p', agent === false ? 'No agent is connected yet. You can choose the text now and connect one before you share.' : 'You pick single paragraphs and names, not whole files.'), h('div.row-btns', go('Choose the text', `/runs/new?project=${id}`, { kind: 'main' }), go('Done for now', `/projects/${id}`))]),
        SHARE(), RETURN(), gate('later', 'Repeat this read on a schedule', [h('p', 'Only if you want it. You can do this at any time.'), h('div.row-btns', go('Set a schedule', `/schedule/project/${id}?set=1`, { kind: 'slim' }))])])
  }
  return { check, choose, found }
}

// A linked project is read again from its page. The answer says which first step fits.
export const readAgain = async (root, ctx, project, { leave, stay } = {}) => {
  const flow = reading(root, ctx, { leave, backTo: project.name, again: () => readAgain(root, ctx, project, { leave, stay }) })
  const agents = store.agents; draft.agentReady = agents ? agents.some(one => one.added) : undefined
  const offer = await prepare(`/projects/${project.id}/read`)
  offer.repository ? flow.check(offer) : flow.choose({ ...offer, kind: 'folder', project_id: project.id })
}
