// Every request goes through here. It never retries.
const session = () => document.querySelector('meta[name="needhound-session"]').content
export class ApiError extends Error {
  constructor(status, { code, message, field } = {}) { super(message || 'Something went wrong in NeedHound.'); Object.assign(this, { status, code: code || 'local', field }) }
}
export const trouble = new EventTarget()

export const api = async (method, path, body) => {
  let response, answer = null
  try {
    response = await fetch('/api' + path, { method, cache: 'no-store', headers: { 'X-NeedHound-Session': session(), ...(body !== undefined && { 'Content-Type': 'application/json' }) }, body: body === undefined ? undefined : JSON.stringify(body) })
    // NeedHound can also stop while its answer is on the way.
    const text = response.status === 403 ? '' : await response.text()
    if (text) answer = JSON.parse(text)
  } catch {
    trouble.dispatchEvent(new Event('lost'))
    throw new ApiError(0, { code: 'lost', message: 'NeedHound is not running.' })
  }
  if (response.status === 403) {
    trouble.dispatchEvent(new Event('restarted'))
    throw new ApiError(403, { code: 'session', message: 'NeedHound restarted.' })
  }
  if (!response.ok) throw new ApiError(response.status, answer?.error)
  return answer
}
// Used once, by the message that says NeedHound is not running. It fails while nothing answers.
export const answers = async () => (await fetch('/api/state', { headers: { 'X-NeedHound-Session': session() } })).status !== 403
export const get = path => api('GET', path)
// PUT prepares, POST approves, DELETE cancels.
export const prepare = (path, body = {}) => api('PUT', path, body)
export const approve = (path, body = {}) => api('POST', path, body)
export const cancel = (path, body = {}) => api('DELETE', path, body)
