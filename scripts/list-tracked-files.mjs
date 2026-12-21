import { spawnSync } from "node:child_process";

const git = spawnSync("git", ["ls-files", "-z", "--", ...process.argv.slice(2)], {
  encoding: "utf8", stdio: ["ignore", "pipe", "inherit"],
});
if (git.error) throw git.error;
process.exitCode = git.status ?? 1;
if (!process.exitCode) console.log(JSON.stringify(git.stdout.split("\0").filter(Boolean)));
