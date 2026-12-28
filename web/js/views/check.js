import { h, button, go, back, icon, badge, kind as type, page, card, time, say, field, copy, notice, said, redraw, focus } from '../ui.js'
import { get, prepare } from '../api.js'
import { need, refresh, store } from '../state.js'
import { idea } from '../model.js'
import { story } from './idea.js'
import { at, day, weight, number } from '../format.js'
import { AGENTS } from '../gates.js'

export const section = 'discover'
const route = topic => `/public/discover/${encodeURIComponent(topic)}`
export const title = data => data.found?.reply.title ?? 'Result'
const find = (topic, ref) => [...topic.analyses, ...(topic.proposals ?? [])].find(one => one.reference === ref)
export const load = async ({ params }) => {
  await need('library', 'projects')
  const topic = await get(route(params.topic)), found = find(topic, params.reference)
  if (!found) throw Object.assign(new Error(), { status: 404, what: 'result' })
  return { topic, found }
}
const DONE = { supported: 'You confirmed this gap', solved: 'You found that this is already solved', insufficient_evidence: 'You found too little evidence' }

export const render = ({ topic, found }, ctx) => {
  const root = h('div.fill'), home = `/discover/${encodeURIComponent(topic.topic)}`
  const old = () => !found.current && !found.assessment
  let kind = null, trouble = null, mine = false, form = { independent: false, same_need: false, gap_confirmed: false, source: '', observation: '', reason: '' }
  const by = () => h('span', found.local ? 'Local rule match, ' : `Returned by ${{ claude: AGENTS.claude, codex: AGENTS.codex }[found.agent] ?? 'your agent'}, `, time(found.received, at))
  const head = { crumb: back(topic.topic, home), acts: button('Copy as JSON', event => copy(JSON.stringify(found, null, 2), event.currentTarget), { glyph: 'copy' }) }
  const asked = found.reviewed.question && h('p.asked', icon('question'), h('span', `You asked: ${found.reviewed.question}`))
  if (found.reply.kind !== 'candidate') return page({ ...head, title: 'The agent found too little evidence', note: [h('span.named', badge({}), topic.topic), by()] }, asked,
    card('What the agent said', {}, h('div.card-pad.stack', h('p', found.reply.reason), h('p', said('claim')), h('div.row-btns', go('Choose other reports', home, { kind: 'main' })))),
    card('Reports it read', { note: String(found.reviewed.reports.length) }, h('ul.ticks', found.reviewed.reports.map(one => h('li', h('div.tick.is-fixed', icon('report'), h('span.strong', one.title), h('span.aside', time(one.published, day)), h('span.more-text', one.excerpt)))))))
  const item = idea({ id: found.reference, revision: 1, recorded_at: found.received, analysis: found, history: [] })
  const save = async () => {
    const wrong = (name, text) => { trouble = { name, text }; draw(); focus(root.querySelector('[aria-invalid="true"], .check .wrong:not(:empty)')) }
    const long = (name, limit) => weight(form[name]) > limit && wrong(name, `Shorten this to ${limit === 1024 ? '1,024' : limit} bytes. It has ${number(weight(form[name]))}.`)
    if (kind === 'supported' && !(form.independent && form.same_need && form.gap_confirmed)) return wrong('confirm', 'Confirm all three, or choose another answer.')
    if (kind !== 'insufficient_evidence') { if (!form.source.trim()) return wrong('source', 'Name the page or document you checked.'); if (!form.observation.trim()) return wrong('observation', 'Write what you found there.'); if (weight(form.source) > 512) return long('source', 512); if (weight(form.observation) > 1024) return long('observation', 1024) }
    else { if (!form.reason.trim()) return wrong('reason', 'Write why the evidence is not enough.'); if (weight(form.reason) > 1024) return long('reason', 1024) }
    const assessment = kind === 'supported' ? { kind, independent: true, same_need: true, gap_confirmed: true, source: form.source.trim(), observation: form.observation.trim() } : kind === 'solved' ? { kind, source: form.source.trim(), observation: form.observation.trim() } : { kind, reason: form.reason.trim() }
    try {
      const answer = await prepare(`${route(topic.topic)}/${found.reference}/check`, { revision: topic.revision, assessment })
      await refresh('state', 'library')
      if (answer.snapshot) { ctx.go(`/updates/${answer.snapshot}`); return notice('Your check is saved. This looks like an idea you already have, so compare the two.', { keep: true }) }
      if (answer.id) { ctx.go(`/ideas/${answer.id}`); return notice('Your check is saved. This is now an idea on Home.') }
      trouble = null; mine = true; await again(); draw(); focus(root.querySelector('h1'))
    } catch (error) {
      const changed = error.code === 'stale' || error.code === 'already_reviewed'
      if (changed) await again().catch(() => {})
      trouble = { name: 'all', text: changed ? 'This topic changed in another window. Your text is still here. Check the reports, then save again.' : `Not saved. ${error.message}` }
      draw(); focus(root.querySelector('.check .say, .column-side .say, .check h2'))
    }
  }
  const again = async () => { topic = await get(route(topic.topic)); found = find(topic, found.reference) ?? { ...found, current: false } }
  ctx.changed = async () => {
    const before = JSON.stringify(found)
    try { await again() } catch (error) { if (error.status === 404) ctx.reload(); return }
    await refresh('library')
    if (JSON.stringify(found) !== before) draw()
  }
  // What the person typed stays readable after the form is gone.
  const typed = () => { const text = [form.source, form.observation, form.reason].map(one => one.trim()).filter(Boolean); return text.length > 0 && h('div', h('p.small.faint', 'What you typed was not saved:'), text.map(one => h('p.text', one))) }
  const input = (name, label, help, rows) => { const node = rows ? h('textarea.input', { rows, 'data-keep': name }) : h('input.input', { type: 'text', autocomplete: 'off', 'data-keep': name }); node.value = form[name]; node.addEventListener('input', () => { form[name] = node.value; if (trouble?.name === name) trouble = null }); return field(label, node, help, trouble?.name === name ? trouble.text : null) }
  const tick = (name, text) => h('label.pick', h('input.box', { type: 'checkbox', checked: form[name], 'data-keep': name, onchange: event => { form[name] = event.target.checked; if (trouble?.name === 'confirm') { trouble = null; draw() } } }), h('span', text))
  const option = (value, name, text) => h('label.pick.option', { class: kind === value && 'is-on' }, h('input.box', { type: 'radio', name: 'finding', checked: kind === value, 'data-keep': value, onchange: () => { kind = value; trouble = null; draw() } }), h('span', h('span.strong', name), h('br'), h('span.small.soft', text)))
  const checking = () => card('Check it yourself', { kind: 'check' }, h('div.card-pad.stack', h('p.soft', found.local ? 'Check both originals, their dates and a current alternative. A word match is not proof. Confirm the gap to add this to Ideas, then choose Save.' : 'Open the reports and the existing solution. Then choose what you found.'), trouble?.name === 'all' && say(trouble.text, { kind: 'alert' }),
    h('fieldset', h('legend.sr', 'What you found'), option('supported', 'The gap is real', 'It becomes an idea.'), kind === 'supported' && h('div.option-more', tick('independent', 'The reports come from different people.'), tick('same_need', 'They describe the same need.'), tick('gap_confirmed', 'The existing solution still does not cover it.'), h('p.wrong', { role: 'alert' }, trouble?.name === 'confirm' && [icon('alert'), h('span', trouble.text)]), input('source', 'What did you check?', 'For example, a documentation page and its version.'), input('observation', 'What did you find?', null, 3)),
      option('solved', 'It is already solved', 'It is kept here, not as an idea.'), kind === 'solved' && h('div.option-more', input('source', 'What solves it?'), input('observation', 'What did you find?', null, 3)),
      option('insufficient_evidence', 'Not enough evidence', 'It is kept here, not as an idea.'), kind === 'insufficient_evidence' && h('div.option-more', input('reason', 'Why is it not enough?', null, 3))),
    h('div.row-btns', button('Save my check', save, { kind: 'main', disabled: !kind }))))
  const outcome = () => { const { assessment } = found, made = store.library.ideas.find(raw => raw.id === found.idea_id); return card(DONE[assessment.kind], { kind: 'check' }, h('div.card-pad.stack', h('p', said('you')), h('p', assessment.observation ?? assessment.reason), h('p.small.faint', assessment.source && [assessment.source, ', '], time(found.assessed, at)), mine ? null : typed(), made ? h('div.row-btns', go('Open the idea', `/ideas/${made.id}`, { kind: 'main' }), h('span.soft', { active: 'Not decided yet', saved: 'Saved', dismissed: 'Dismissed', implemented: 'Implemented' }[made.history[0]?.state ?? 'active'])) : assessment.kind === 'supported' ? h('p.soft', 'The idea was removed or joined with another one.') : null)) }
  // Newer reports exist, so this result can no longer be checked here.
  const passed = () => { const text = typed(); return [topic.partial ? say('A newer search of this topic is not complete. Finish it, then check this result.', { title: 'Finish the search first', actions: go('Open the search', home) }) : say('This topic has newer reports, so this result can no longer be checked. Choose reports from the new search and ask again.', { title: 'Newer reports exist', actions: go('Open the new search', home) }), text && card('Your text', { kind: 'check' }, h('div.card-pad', text))] }
  const draw = () => redraw(root, page({ ...head, kind: 'is-check', title: item.title, note: [type(item), h('span.named', badge({}), topic.topic), by(), found.local ? 'Proposal, not an agent result' : said('claim')] }, asked,
    story(item, { below: [said('claim'), item.alternative.comparison && h('blockquote', h('p.text', h('mark', item.alternative.comparison.quote)))], side: old() ? passed() : found.assessment ? outcome() : checking() })))
  draw()
  return root
}
