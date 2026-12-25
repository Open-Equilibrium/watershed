#!/usr/bin/env node
import { fileURLToPath } from "node:url";
import { lockLines } from "./locked-download.mjs";

const [[release, , , reviewed]] = lockLines(fileURLToPath(new URL("../liquid/llama.lock", import.meta.url)));
if (Number.isNaN(Date.parse(reviewed))) throw new Error("liquid/llama.lock does not say up to when the advisories were read");
const token = process.env.GH_TOKEN;
const url = "https://api.github.com/repos/ggml-org/llama.cpp/security-advisories?sort=published&direction=desc&per_page=100";
const response = await fetch(url, {
  headers: { Accept: "application/vnd.github+json", ...(token && { Authorization: `Bearer ${token}` }) },
});
if (!response.ok) throw new Error(`read the advisories of llama.cpp: ${response.status}`);
const published = await response.json();
if (!Array.isArray(published) || !published.length) throw new Error("the advisories of llama.cpp are missing");
const unread = published.filter(({ published_at }) => Date.parse(published_at) > Date.parse(reviewed));
for (const { ghsa_id, published_at, severity, summary, html_url } of unread) {
  console.error(`${ghsa_id} (${severity}, ${published_at}): ${summary}\n  ${html_url}`);
}
if (unread.length) {
  console.error(`Check whether llama.cpp ${release}, as Liquid builds it, is affected. Move the pin if it is, then the time in liquid/llama.lock.`);
  process.exitCode = 1;
}
