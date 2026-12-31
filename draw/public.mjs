import {readdirSync} from "node:fs"
import {join} from "node:path"
import {copied} from "../scripts/css-pages/copy.mjs"

const from = "draw/public"
const names = readdirSync(from).sort()
if (names.length !== 1130 || names.some(name => !/^[a-d][0-9]{3}$/.test(name))) throw Error("wrong public set")
for (const name of names) copied(join(from,name),join("target/release/examples/fixtures",name))
