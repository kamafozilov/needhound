// Turns the API's records into the one shape that views draw.
import { brief, NEED_LINE, GAP_LINE, KIND_NAMES } from './format.js'

const FILE = id => id.split('#')[0]
export const decision = history => !history?.length ? 'active' : ({ saved: 'saved', dismissed: 'dismissed', implemented: 'implemented' })[history[0].state] ?? 'active'

export const idea = (raw, projects = []) => {
  const { recommendation, analysis } = raw
  const project = projects.find(item => String(item.id) === String(raw.project_id))
  const base = {
    raw, id: raw.id, revision: raw.revision, recorded: raw.recorded_at, history: raw.history ?? [], decision: decision(raw.history), version: raw.history?.[0]?.version ?? 0, decided: raw.history?.[0]?.decided_at,
    checks: raw.checks ?? [], updates: raw.updates ?? [], notes: raw.notes ?? [], agent: raw.agent, example: raw.example,
    resolved: Boolean(raw.checks?.[0]?.source), updated: raw.updates?.[0]?.date ?? raw.recorded_at
  }
  if (analysis) {
    const { reply, reviewed, assessment } = analysis
    return { ...base, kind: 'discover', type: 'new', title: reply.title, audience: reply.audience, need: reply.need, needLine: reply.need_line || brief(reply.need, NEED_LINE), gap: reply.gap, gapLine: reply.gap_line || brief(reply.gap, GAP_LINE), proposal: reply.proposal,
      from: { name: 'Discover', topic: reviewed.selection.topic, reference: analysis.reference }, agent: analysis.agent ?? raw.agent, received: analysis.received,
      alternative: { name: reply.alternative, does: reply.existing_capability, comparison: reply.comparison },
      check: assessment && { ...assessment, at: analysis.assessed },
      evidence: reviewed.reports.map(report => ({ id: report.id, kind: 'report', label: report.title, where: report.id.startsWith('github') ? 'GitHub issue' : 'Ask HN', date: report.published, text: report.excerpt, url: report.url, quote: reply.reports.find(item => item.id === report.id)?.quote })) }
  }
  const { summary, reports, alternative, type, audience } = recommendation
  return { ...base, kind: 'project', type: type ?? null, title: summary.title, audience: audience ?? null, need: summary.observation, needLine: summary.need_line || brief(summary.observation, NEED_LINE), gap: summary.gap, gapLine: summary.gap_line || brief(summary.gap, GAP_LINE), proposal: summary.proposal,
    from: { id: raw.project_id, name: project?.name ?? raw.github?.repository ?? 'Project', mark: project?.mark ?? 0, github: raw.github }, received: raw.recorded_at,
    alternative: { name: alternative.id, does: alternative.text, url: alternative.url },
    evidence: reports.map(report => ({ id: report.id, kind: raw.example ? 'report' : raw.github ? 'repo' : 'file', label: report.heading || FILE(report.id), where: raw.example ? `GitHub issue, ${report.id}` : FILE(report.id), text: report.text, url: report.url })) }
}
export const sources = item => { const many = item.evidence.length, word = item.evidence[0]?.kind === 'report' ? 'public report' : 'note'; return `${many} ${word}${many === 1 ? '' : 's'}` }
export const kindOf = item => KIND_NAMES[item.type]
// Two parts for the line under a title: the type, then who has the problem. Never a guess.
export const forWhom = item => !item.type && !item.audience ? [null, 'Type and audience not recorded'] : [kindOf(item) ?? 'Type not recorded', item.audience || 'Audience not recorded']
// Newest first. Records without a date come last, and equal dates keep their order.
export const newest = when => (a, b) => { const one = when(a) ?? '', two = when(b) ?? ''; return one === two ? 0 : one < two ? 1 : -1 }
// What another window did to an idea since this one drew it. Only a decision can be undone from a list.
export const moved = (before, item) => before.version !== item.version || before.revision !== item.revision || before.resolved !== item.resolved || before.removed !== item.removed
export const elsewhere = (before, item) => {
  const decided = !item.removed && before.version !== item.version
  const what = item.removed ? 'Removed' : decided ? { saved: 'Saved', dismissed: 'Dismissed', implemented: 'Marked as implemented' }[item.decision] ?? (before.decision === 'saved' ? 'Removed from Saved' : 'Restored') : before.resolved !== item.resolved ? (item.resolved ? 'Gap closed' : 'Gap reopened') : 'Updated'
  return { text: `${what} in another window`, final: !decided }
}
// What the server needs to know which idea a person looked at.
export const target = item => ({ idea_id: item.id, revision: item.revision, project_id: item.raw.project_id ?? null, decision_version: item.version })
// The parts of an idea that are not evidence, as the server names them in a list of changes.
export const TEXTS = ['Title', 'Proposal', 'Gap']
// The name of a source as people know it.
export const cite = id => id.startsWith('github:') ? `GitHub issue ${id.slice(7)}` : id.replace(/^(hn|ask):/, 'Ask HN ')
// Home shows active and saved ideas whose gap is still open, newest meaningful update first.
export const open = items => items.filter(item => !item.resolved && (item.decision === 'active' || item.decision === 'saved')).sort(newest(item => item.updated))
export const waits = item => !item.resolved && item.decision === 'active'
export const gone = item => item.resolved || item.removed || item.decision === 'dismissed' || item.decision === 'implemented'
// The numbers in the sidebar, straight from the records, because they are drawn often.
export const tally = (raws = []) => {
  const found = { decide: 0, projects: {} }
  for (const raw of raws) {
    const state = decision(raw.history)
    if (raw.checks?.[0]?.source || (state !== 'active' && state !== 'saved')) continue
    if (state === 'active') found.decide++
    if (raw.project_id) found.projects[raw.project_id] = (found.projects[raw.project_id] ?? 0) + 1
  }
  return found
}
export const DECIDED = { save: 'Saved', unsave: 'Removed from Saved', dismiss: 'Dismissed', implement: 'Marked as implemented', restore: 'Restored', undo: 'Undone' }
