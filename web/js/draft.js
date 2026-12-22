// What the user is preparing, in memory only. A reload loses it on purpose.
export const draft = { reads: new Map(), topic: null, ideas: new Map(), back: null }
// The list that an idea was opened from: for its Back button, for the previous and next idea, and for the row that is current after Back.
export const origin = { name: 'Ideas', href: '/ideas', ids: [], last: null }
export const from = (name, href, items = []) => Object.assign(origin, { name, href, ids: items.map(one => one.id), last: origin.href === href ? origin.last : null })
// Places opened since the page loaded, newest first, for search.
export const recent = []
// draft.reads: project ID to { read, items, expires, files, at, chosen, question }
// draft.topic: { topic, revision, reports, question }
// draft.ideas: idea ID to { question, agent }
// draft.opening: the ID of a run whose agent opens when its screen is ready
// draft.back: { name, agent, href }, the text that waits while the user connects an agent
