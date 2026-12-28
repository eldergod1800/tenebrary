// node apps/web/test/merge.mjs
import assert from "node:assert/strict"
import { merge } from "../src/merge.js"

const block = (text, i) => ({ i, kind: "paragraph", text, editable: true })
const doc = s => [...s].map(block)
const text = rows => rows.map(r => r.text).join("")
const run = (base, mine, theirs, active) => {
    const b = doc(base), rows = mine(b.map(x => ({ ...x })))
    const t = doc(theirs), out = merge(rows, b, t, active === undefined ? null : rows[active])
    for (const r of out) if (r.i >= 0) assert.ok(t[r.i], "a place that exists")
    assert.equal(new Set(out.filter(r => r.i >= 0).map(r => r.i)).size, out.filter(r => r.i >= 0).length, "each place once")
    return out
}
const set = (n, to) => rows => { rows[n].text = to; return rows }
const as = rows => rows

assert.equal(text(run("abc", as, "xabyc")), "xabyc", "theirs alone")
assert.equal(text(run("abc", set(1, "B"), "xabc")), "xaBc", "both, different lines")
assert.equal(text(run("abc", set(1, "B"), "a1c")), "a1Bc", "the same line on both: both stay")
assert.equal(text(run("abc", set(1, "B"), "ac")), "aBc", "changed here, removed there")
assert.equal(text(run("abc", as, "ac")), "ac", "removed there")
assert.equal(text(run("abc", r => r.toSpliced(1, 1), "abcd")), "acd", "removed here, more there")
assert.equal(text(run("abc", as, "a1c", 1)), "a1bc", "the line with the cursor stays")
assert.equal(text(run("", () => [{ ...block("", -1) }], "ab")), "ab", "an empty line made to write on")
assert.equal(text(run("aaa", set(2, "Z"), "aaaa")), "aaZa", "equal lines")
assert.equal(run("abc", r => (r.push({ ...block("n", -1), from: 2 }), r), "xabc").at(-1).from, 3, "split-off lines still know their origin")

// Any two edits: what either side wrote is there afterwards.
let seed = 7
const rnd = n => (seed = (seed * 1103515245 + 12345) % 2147483648) % n
for (let k = 0; k < 20000; k++) {
    const base = Array.from({ length: rnd(7) }, () => "abc"[rnd(3)]).join("")
    let here = 0, there = 0
    const mine = [], written = []
    const change = (list, make, next) => { for (let c = rnd(4); c > 0; c--) { const at = rnd(list.length + 1); rnd(3) ? list.splice(at, rnd(2), make(next())) : list.splice(at, 1) } }
    const theirs = doc(base)
    change(theirs, t => block(t, -1), () => "T" + ++there)
    theirs.forEach((t, i) => { t.i = i })
    const b = doc(base), rows = b.map(x => ({ ...x }))
    change(rows, t => block(t, -1), () => "M" + ++here)
    if (rows.length && rnd(2)) rows[rnd(rows.length)].text = "M" + ++here
    for (const r of rows) if (r.text[0] === "M") mine.push(r.text)
    for (const t of theirs) if (t.text[0] === "T") written.push(t.text)
    const out = merge(rows, b, theirs, rnd(2) ? rows[0] : null).map(r => r.text)
    for (const t of [...mine, ...written]) assert.equal(out.filter(o => o === t).length, 1, `${t} once: ${base} | ${out}`)
}
console.log("merge: ok")
