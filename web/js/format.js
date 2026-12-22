// Dates, sizes, short lines and commands. No view formats these itself.
let offset = 0
export const setClock = seconds => { offset = seconds - Date.now() / 1000 }
export const now = () => Date.now() / 1000 + offset

// The API uses three time forms: Unix seconds, "YYYY-MM-DD HH:MM:SS" in UTC, and RFC 3339.
export const seconds = value => {
  if (value == null) return null
  if (typeof value === 'number') return value
  const text = /^\d{4}-\d\d-\d\d$/.test(value) ? value + 'T12:00:00Z' : value.includes('T') ? value : value.replace(' ', 'T') + 'Z'
  const parsed = Date.parse(text)
  return Number.isNaN(parsed) ? null : parsed / 1000
}

// Making a formatter is slow, so each one is made once for the time zone of the computer.
const made = new Map()
const show = (date, options) => { const key = JSON.stringify(options) + date.getTimezoneOffset(); if (!made.has(key)) made.set(key, new Intl.DateTimeFormat('en-GB', options)); return made.get(key).format(date) }
const dayNumber = date => Math.floor((date.getTime() / 60000 - date.getTimezoneOffset()) / 1440)
const clock = date => show(date, { hour: '2-digit', minute: '2-digit' })

export const day = value => {
  const date = new Date(seconds(value) * 1000), today = new Date(now() * 1000), away = dayNumber(date) - dayNumber(today)
  if (away === 0) return 'Today'
  if (away === -1) return 'Yesterday'
  if (away === 1) return 'Tomorrow'
  const year = date.getFullYear() === today.getFullYear() ? {} : { year: 'numeric' }
  return show(date, { day: 'numeric', month: 'short', ...year })
}
export const weekday = value => show(new Date(value * 1000), { weekday: 'short' })
export const when = value => `${day(value)}, ${clock(new Date(seconds(value) * 1000))}`
export const mid = text => text.replace(/^(Today|Yesterday|Tomorrow)/, word => word.toLowerCase())
export const at = value => mid(when(value))
// The time for today, the day for anything older. For a narrow column.
export const brisk = value => { const [name, time] = when(value).split(', '); return name === 'Today' ? time : name }
export const due = value => `${day(value)} at ${clock(new Date(seconds(value) * 1000))}`
export const next = value => mid(due(value))
export const full = value => show(new Date(seconds(value) * 1000), { dateStyle: 'full', timeStyle: 'long' })
export const iso = value => new Date(seconds(value) * 1000).toISOString()
export const left = value => {
  const rest = Math.max(0, Math.round(value))
  return `${Math.floor(rest / 60)}:${String(rest % 60).padStart(2, '0')}`
}

const digits = new Intl.NumberFormat('en-GB')
export const number = value => digits.format(value)
export const count = (value, one, many = one + 's') => `${number(value)} ${value === 1 ? one : many}`
export const bytes = value => count(value, 'byte')
export const size = value => { if (value < 1024) return bytes(value); const large = value >= 1048576, amount = value / (large ? 1048576 : 1024); return `${amount.toFixed(amount < 10 ? 1 : 0)} ${large ? 'MB' : 'KB'}` }
export const weight = text => new TextEncoder().encode(text).length
export const list = items => new Intl.ListFormat('en-GB', { type: 'conjunction' }).format(items).replace(/, and /, ' and ')
export const sentence = text => text ? text[0].toUpperCase() + text.slice(1) : text

// The fallback for a missing short line: the first sentence, cut at a word.
export const NEED_LINE = 60, GAP_LINE = 48
export const brief = (text, limit) => {
  const first = (text || '').trim().split(/(?<=[.!?])\s/)[0].replace(/[.]$/, '')
  if ([...first].length <= limit) return first
  const cut = [...first].slice(0, limit - 1).join('')
  return cut.slice(0, Math.max(cut.lastIndexOf(' '), limit / 2)).replace(/[\s,;:]+$/, '') + '…'
}

export const every = hours => ({ 6: 'Every 6 hours', 24: 'Every 24 hours', 168: 'Every 7 days' })[hours] ?? `Every ${hours} hours`
export const KIND_NAMES = { feature: 'Feature', improvement: 'Improvement', technology: 'Technology', new: 'New project' }
