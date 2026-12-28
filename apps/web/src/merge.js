// SPDX-License-Identifier: GPL-3.0-or-later
// Another device changed the text that is open here, maybe while it's being
// written: brings both together, line by line.

const same = b => JSON.stringify({ ...b, i: 0, image: 0 })
const touched = (r, was) => ["text", "kind", "checked", "level", "indent"].some(k => (r[k] ?? 0) !== (was[k] ?? 0))

/// `rows`: the lines here (`i`: their place in `base`, what was saved last;
/// -1: new). `theirs`: the text as it is now. → the lines to show, known by
/// their places in `theirs`. A line changed on both sides stays twice.
/// `active`: the line with the cursor; it's never taken away.
export function merge(rows, base, theirs, active) {
    // Lines that are still there as they were: the longest common run.
    const a = base.map(same), b = theirs.map(same), w = b.length + 1
    const len = new Uint32Array((a.length + 1) * w)
    for (let x = a.length - 1; x >= 0; x--) for (let y = b.length - 1; y >= 0; y--) len[x * w + y] = a[x] === b[y] ? len[(x + 1) * w + y + 1] + 1 : Math.max(len[(x + 1) * w + y], len[x * w + y + 1])
    const place = new Map()
    for (let x = 0, y = 0; x < a.length && y < b.length;) {
        if (a[x] === b[y]) place.set(x++, y++)
        else if (len[(x + 1) * w + y] >= len[x * w + y + 1]) x++
        else y++
    }
    const out = []
    for (const r of rows) {
        const was = base[r.i]
        if (was && place.has(r.i)) r.i = place.get(r.i)
        else if (was && r !== active && !touched(r, was)) continue   // changed or removed there, not here
        else if (!was && !r.text && r.editable && r !== active && theirs.length) continue
        else r.i = -1
        r.from = place.get(r.from)
        out.push(r)
    }
    // What is new there goes after the line it follows.
    const kept = new Set(place.values())
    theirs.forEach((t, y) => {
        if (kept.has(y)) return
        let at = 0
        for (let before = y - 1; before >= 0 && !at; before--) at = out.findIndex(r => r.i === before) + 1
        out.splice(at, 0, { ...t, i: y })
    })
    return out
}
