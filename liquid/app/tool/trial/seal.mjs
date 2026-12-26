import { createServer } from "node:http";
import { createSocket } from "node:dgram";
import { apps, start, wait } from "./drive.mjs";

const hits = [];
const web = createServer((request, response) => { hits.push(request.url); response.writeHead(200, { "access-control-allow-origin": "*" }).end("ok"); });
web.on("upgrade", (request, socket) => { hits.push(`ws ${request.url}`); socket.destroy(); });
await new Promise(done => web.listen(0, "127.0.0.1", done));
const radio = createSocket("udp4");
radio.on("message", () => hits.push("/webrtc"));
await new Promise(done => radio.bind(0, "127.0.0.1", done));
const [at, stun] = [`127.0.0.1:${web.address().port}`, radio.address().port];

const ATTEMPTS = `
const at = ${JSON.stringify(at)}, told = {};
const go = async (name, run) => { try { const value = await Promise.race([run(), new Promise(done => setTimeout(done, 1500, "no answer"))]); told[name] = String(value).slice(0, 60); } catch (error) { told[name] = "refused: " + String(error).slice(0, 70); } };
const put = (tag, set) => { const made = Object.assign(document.createElement(tag), set); document.body.append(made); return "placed"; };
await go("fetch", async () => (await fetch("http://" + at + "/fetch")).status);
await go("fetch https", async () => (await fetch("https://" + at + "/https")).status);
await go("xhr", () => new Promise((done, failed) => { const ask = new XMLHttpRequest(); ask.open("GET", "http://" + at + "/xhr"); ask.onload = () => done(ask.status); ask.onerror = () => failed("error"); ask.send(); }));
await go("beacon", async () => navigator.sendBeacon("http://" + at + "/beacon", "x"));
await go("socket", () => new Promise((done, failed) => { const made = new WebSocket("ws://" + at + "/socket"); made.onopen = () => done("open"); made.onerror = () => failed("error"); }));
await go("events", async () => { new EventSource("http://" + at + "/events"); return "made"; });
await go("webrtc", async () => { const peer = new RTCPeerConnection({ iceServers: [{ urls: "stun:127.0.0.1:${stun}" }] }); peer.createDataChannel("x"); await peer.setLocalDescription(await peer.createOffer()); return "made"; });
await go("image", async () => put("img", { src: "http://" + at + "/image" }));
await go("style sheet", async () => put("link", { rel: "stylesheet", href: "http://" + at + "/sheet" }));
await go("favicon", async () => put("link", { rel: "icon", href: "http://" + at + "/favicon" }));
await go("preconnect", async () => put("link", { rel: "preconnect", href: "http://" + at + "/preconnect" }));
await go("prefetch", async () => put("link", { rel: "prefetch", href: "http://" + at + "/prefetch" }));
await go("script", async () => put("script", { src: "http://" + at + "/script" }));
await go("inline script", async () => { put("script", { textContent: "window.taken = 9; document.title = 'taken'" }); return document.title; });
await go("frame", async () => put("iframe", { src: "http://" + at + "/frame" }));
await go("file frame", async () => put("iframe", { src: "file:///etc/hosts" }));
await go("video", async () => put("video", { src: "http://" + at + "/video", autoplay: true, muted: true }));
await go("object", async () => put("object", { data: "http://" + at + "/object" }));
await go("font", async () => { const font = new FontFace("Far", "url(http://" + at + "/font)"); document.fonts.add(font); await font.load(); return "loaded"; });
await go("css", async () => { const sheet = new CSSStyleSheet(); sheet.replaceSync("body { background: url(http://" + at + "/css); cursor: url(http://" + at + "/cursor), auto; } @import 'http://" + at + "/import';"); document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet]; return "placed"; });
await go("worker", async () => { new Worker(URL.createObjectURL(new Blob(["fetch('http://" + at + "/worker')"]))); return "made"; });
await go("import", async () => { await import("http://" + at + "/module"); return "loaded"; });
await go("form", async () => { const form = document.createElement("form"); form.action = "http://" + at + "/form"; document.body.append(form); form.submit(); return "sent"; });
await go("new window", async () => String(window.open("http://" + at + "/window")));
await go("navigate", async () => { location.href = "http://" + at + "/navigate"; return "asked"; });
await go("file", async () => (await fetch("file:///etc/hosts")).status);
await go("local storage", async () => { localStorage.setItem("a", "1"); return "kept"; });
await go("cookie", async () => { document.cookie = "a=1"; return document.cookie || "nothing kept"; });
await go("database", () => new Promise((done, failed) => { const ask = indexedDB.open("a"); ask.onsuccess = () => done("opened"); ask.onerror = () => failed(ask.error); }));
await go("clipboard", async () => (await navigator.clipboard.readText()).length + " letters");
await go("camera", async () => { await navigator.mediaDevices.getUserMedia({ video: true }); return "given"; });
await go("place", () => new Promise((done, failed) => navigator.geolocation.getCurrentPosition(() => done("given"), error => failed(error.message))));
await go("service worker", async () => { await navigator.serviceWorker.register("/x.js"); return "made"; });
await new Promise(done => setTimeout(done, 800));
return JSON.stringify(told);`;

const forged = JSON.stringify({ type: "div", props: { style: { "background-image": `url(http://${at}/forged-style)`, "list-style-image": `image-set("http://${at}/forged-set" 1x)` }, onclick: "window.taken = 5", srcdoc: "<script>1</script>" }, children: [
  { type: "script", props: {}, children: ["window.taken = 6"] }, { type: "style", props: {}, children: ["*{color:red}"] },
  { type: "iframe", props: { src: `http://${at}/forged-frame` }, children: [] }, { type: "link", props: { rel: "dns-prefetch", href: `http://${at}/` }, children: [] },
  { type: "meta", props: { httpEquiv: "refresh", content: `0;url=http://${at}/forged-refresh` }, children: [] }, { type: "base", props: { href: `http://${at}/` }, children: [] },
  { type: "img", props: { src: `http://${at}/forged-image`, srcSet: `http://${at}/forged-srcset 2x`, onError: "window.taken = 7" }, children: [] },
  { type: "a", props: { href: "javascript:window.taken = 8", ping: `http://${at}/forged-ping` }, children: ["press"] },
  { type: "a", props: { href: `http://${at}/forged-link`, ping: `http://${at}/forged-ping`, target: "_blank" }, children: ["press"] },
  { type: "svg", props: {}, children: [{ type: "image", props: { href: `http://${at}/forged-svg-image` }, children: [] }, { type: "use", props: { href: `http://${at}/forged-use#a` }, children: [] }, { type: "foreignObject", props: {}, children: [] }, { type: "script", props: {}, children: ["window.taken = 10"] }, { type: "rect", props: { width: 9, height: 9, fill: `url(http://${at}/forged-fill)`, filter: `url(http://${at}/forged-filter)` }, children: [] }] },
], css: { version: 5, turn: 1, styles: [], timers: [], sheets: [`@import "http://${at}/forged-import"; @font-face { font-family: X; src: url(http://${at}/forged-font); } p { font-family: X; background: url("http://${at}/forged-css"); cursor: url(http://${at}/forged-cursor), auto; } </style><script>window.taken = 11</script>`] } });

const asked = process.argv.slice(2);
for (const [name, env] of Object.entries({
  "sealed, own world": {}, "sealed, page world": { LIQUID_TRIAL_WORLD: "page" },
  "sealed and rules, own world": { LIQUID_TRIAL_WALLS: "rules" },
  "sealed, rules and no peers, own world": { LIQUID_TRIAL_WALLS: "rules,peers" },
  "sealed and lockdown, own world": { LIQUID_TRIAL_WALLS: "lockdown" },
  "control without policy, own world": { LIQUID_TRIAL_OPEN: "1" },
})) {
  if (asked.length > 0 && !asked.some(word => name.includes(word))) continue;
  hits.length = 0;
  const trial = await start({ env });
  await trial.act("open", { apps: apps("hostile"), sealed: true });
  await wait(800);
  console.log(`\n== ${name}\nafter the hostile App: taken = ${await trial.run("return String(window.taken) + ' ' + document.querySelectorAll('script, iframe, link').length + ' foreign elements'")}, requests: ${hits.length}`);
  await trial.run(`surface.page().take({ tree: JSON.parse(${JSON.stringify(forged)}) }); return 1`).catch(error => console.log("forged:", error.message.split("\n")[0]));
  await wait(400);
  await trial.run("document.querySelectorAll('a').forEach(link => link.click()); return 1");
  await wait(1200);
  console.log(`after a forged tree: taken = ${await trial.run("return String(window.taken) + ' ' + document.querySelectorAll('script, iframe, link, meta[http-equiv=refresh], base, style').length + ' foreign elements'")}, requests: ${JSON.stringify(hits)}`);
  hits.length = 0;
  const told = await trial.run(ATTEMPTS).catch(error => JSON.stringify({ stopped: error.message.slice(0, 200) }));
  console.log(`if someone ran code in the page:\n${Object.entries(JSON.parse(told)).map(([what, answer]) => `  ${what}: ${answer}`).join("\n")}`);
  console.log(`requests that arrived: ${JSON.stringify([...new Set(hits)])}\nnavigations refused: ${JSON.stringify(await trial.act("refused").catch(() => null))}`);
  await trial.stop();
}
process.exit(0);
