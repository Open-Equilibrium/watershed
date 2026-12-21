import { readFileSync } from "node:fs";

const jobs = readFileSync(0, "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line));
const minutes = (item) =>
  item.started_at && item.completed_at
    ? (Date.parse(item.completed_at) - Date.parse(item.started_at)) / 60000
    : null;
const format = (value) => (value === null ? "–" : value.toFixed(1));

const done = jobs.filter((job) => minutes(job) !== null).sort((a, b) => a.started_at.localeCompare(b.started_at));
const runner = done.reduce((sum, job) => sum + minutes(job), 0);
const wall = done.length
  ? (Math.max(...done.map((job) => Date.parse(job.completed_at))) -
      Math.min(...done.map((job) => Date.parse(job.started_at)))) / 60000
  : 0;
const lines = [
  "## Runtime",
  "",
  `Wall ${format(wall)} min · runner ${format(runner)} min across ${done.length} jobs`,
  "",
  "| Job | Step | Result | Minutes |",
  "|---|---|---|---:|",
];
for (const job of done) {
  lines.push(`| **${job.name}** | | ${job.conclusion} | **${format(minutes(job))}** |`);
  for (const step of job.steps ?? []) {
    if (step.conclusion !== "skipped") {
      lines.push(`| | ${step.name} | ${step.conclusion ?? step.status} | ${format(minutes(step))} |`);
    }
  }
}
process.stdout.write(lines.join("\n") + "\n");
