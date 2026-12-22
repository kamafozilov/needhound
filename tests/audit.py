"""Look for what a person cannot see, reach or read on the open page: accessibility rules, parts that
overlap, cut text and sideways scrolling. design.py uses this for every drawn state, shell.py for every address
of the real server. In your own check, call audit(page) on any screen."""

import base64
import hashlib
import io
import tarfile
import urllib.request
from functools import cache

from fixture import ROOT

VERSION = "4.14.1"
DIGEST = "FHfa+lmNjQZfJz1q8wKqIDwC6DExcHt/pkjNQb09a3NPjCKg2rhu5qb2S4r76ASyFNNtuFooJpZe37OgudVGtQ=="

RULES = """async () => {
  const run = await axe.run({ exclude: ['.design-bar'] }, { resultTypes: ['violations'],
    runOnly: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice'] })
  return run.violations.flatMap(rule => rule.nodes.map(node =>
    [rule.id, node.target.join(' '), (node.any[0] ?? node.all[0] ?? node.none[0])?.message]))
}"""

LAYOUT = r"""() => {
  const found = [], style = node => getComputedStyle(node), box = node => node.getBoundingClientRect()
  const name = node => `${node.tagName.toLowerCase()}.${[...node.classList].join('.')} "${(node.getAttribute('aria-label') ?? node.textContent).trim().slice(0, 40)}"`
  const seen = node => box(node).width > 1 && box(node).height > 1 && style(node).visibility !== 'hidden' && !node.closest('.sr, [hidden], .steady > :last-child, .design-bar')
  const above = (node, test) => { for (let up = node; up && up !== document.body; up = up.parentElement) if (test(style(up))) return up; return null }
  const front = [...document.querySelectorAll('dialog[open]')].pop() ?? document
  if (document.documentElement.scrollWidth > innerWidth) found.push(['page scrolls sideways', '', ''])
  for (const node of front.querySelectorAll('#top *, #main *, dialog *')) {
    if (!seen(node) || node.closest('svg')) continue
    const place = box(node), look = style(node)
    if ((place.right > innerWidth + 1 || place.left < -1) && !above(node.parentElement, up => /auto|scroll|hidden/.test(up.overflowX)) && !node.closest('.river'))
      found.push(['outside the window', name(node), Math.round(place.right - innerWidth)])
    if (node.clientWidth && node.scrollWidth > node.clientWidth + 1 && look.overflowX === 'visible' && look.display !== 'inline'
      && node.matches('button, a, p, h1, h2, h3, dt, dd, label, .btn, .seg, small') && !node.querySelector('.sr') && !node.matches('.way-in'))
      found.push(['text spills out', name(node), node.scrollWidth - node.clientWidth])
    if (node.matches('.btn, .seg > *') && place.height > 60 && look.whiteSpace === 'nowrap') found.push(['button too tall', name(node), Math.round(place.height)])
  }
  const parts = [...front.querySelectorAll('button, a, input, textarea, .badge, .label, h1, h2, h3, p, time, dd, dt')]
    .filter(node => seen(node) && box(node).top < innerHeight && box(node).bottom > 0 && !node.closest('.notices, .menu, svg') && (front !== document || !node.closest('dialog')))
    .map(node => {
      const range = document.createRange(); range.selectNodeContents(node)
      const whole = node.matches('button, input, textarea, .badge, .btn, .tab, .is-cut, .lead-cut, .row-title') || node.querySelector('.sr') || style(node).overflow !== 'visible'
      return { node, place: (whole ? node : range).getBoundingClientRect(), pin: above(node, up => /sticky|fixed/.test(up.position)),
        frame: above(node.parentElement, up => /auto|scroll|hidden|clip/.test(up.overflowY)) }
    })
  parts.forEach((a, index) => { for (const b of parts.slice(index + 1)) {
    if (a.pin !== b.pin || a.frame !== b.frame || a.node.contains(b.node) || b.node.contains(a.node)) continue
    const x = Math.min(a.place.right, b.place.right) - Math.max(a.place.left, b.place.left), y = Math.min(a.place.bottom, b.place.bottom) - Math.max(a.place.top, b.place.top)
    if (x > 3 && y > 4) found.push(['overlap', `${name(a.node)} and ${name(b.node)}`, `${Math.round(x)}x${Math.round(y)}`])
  } })
  return found
}"""


@cache
def axe():
    """The accessibility rules of axe-core. It is a test tool only, so it is downloaded and not kept here."""
    kept = ROOT / f"target/axe-core-{VERSION}.tgz"
    if not kept.exists():
        with urllib.request.urlopen(f"https://registry.npmjs.org/axe-core/-/axe-core-{VERSION}.tgz", timeout=60) as answer:
            data = answer.read()
        kept.parent.mkdir(exist_ok=True)
        part = kept.with_suffix(f".{hashlib.sha256(data).hexdigest()[:8]}")
        part.write_bytes(data)
        part.rename(kept)
    data = kept.read_bytes()
    assert base64.b64encode(hashlib.sha512(data).digest()).decode() == DIGEST, f"{kept} is not axe-core {VERSION}"
    with tarfile.open(fileobj=io.BytesIO(data)) as package:
        return package.extractfile("package/axe.min.js").read().decode()


def audit(page):
    page.evaluate("document.fonts.ready.then(() => 0)")
    found = page.evaluate(LAYOUT)
    page.evaluate(axe())
    found += page.evaluate(RULES)
    assert not found, page.url + "".join(f"\n    {rule}: {what} {more}" for rule, what, more in found[:20])


LOOKS = [((1440, 900), "light"), ((1440, 900), "dark"), ((1024, 768), "light"), ((1024, 768), "dark"),
         ((720, 900), "light"), ((720, 900), "dark")]


def looks(page, output, name):
    """Audit the open screen, and take its picture, at three sizes in both themes."""
    for (width, height), theme in LOOKS:
        page.set_viewport_size({"width": width, "height": height})
        page.emulate_media(color_scheme=theme, reduced_motion="reduce")
        page.wait_for_timeout(200)
        audit(page)
        if output:
            # To hide the text cursor, Playwright adds a style in WebKit, which the page policy refuses.
            page.screenshot(path=output / f"{name}-{width}-{theme}.png", caret="initial")
    page.set_viewport_size({"width": 1440, "height": 900})
    page.emulate_media(color_scheme="light", reduced_motion="reduce")
