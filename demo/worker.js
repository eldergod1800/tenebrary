// SPDX-License-Identifier: GPL-3.0-or-later
// Holds the vault. One request at a time, in the order they were asked.
import init, * as pim from "./pim_web.js"

const direct = ["sign_in", "sign_in_again", "device", "sync_now", "sign_out", "file", "add_file", "demo", "sealed"]
const ready = init()

onmessage = async ({ data: { id, name, args } }) => {
    try {
        await ready
        const value = direct.includes(name) ? pim[name](...args) : pim.call(name, JSON.stringify(args))
        postMessage({ id, value }, value instanceof Uint8Array ? [value.buffer] : [])
    } catch (e) {
        postMessage({ id, error: typeof e === "string" ? e : "Something went wrong in this tab. Reload it and sign in again.", broken: typeof e !== "string" })
        if (typeof e !== "string") console.error(e)
    }
}
