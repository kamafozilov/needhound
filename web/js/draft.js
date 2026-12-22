// What the user is preparing, in memory only. A reload loses it on purpose.
export const draft = { reads: new Map(), topic: null, ideas: new Map(), back: null }
// The list that an idea was opened from, for its Back button. `shown` holds the IDs in the order of that list.
export const origin = { name: 'Home', href: '/' }
export const from = (name, href, items) => Object.assign(origin, { name, href, shown: { href, ids: items.map(item => item.id) } })
// Places opened since the page loaded, newest first, for search.
export const recent = []
// draft.reads: project ID to { read, items, expires, files, at, chosen, question }
// draft.topic: { topic, revision, reports, question }
// draft.ideas: idea ID to { question, agent }
// draft.opening: the ID of a run whose agent opens when its screen is ready
// draft.back: { name, agent, href }, the text that waits while the user connects an agent
