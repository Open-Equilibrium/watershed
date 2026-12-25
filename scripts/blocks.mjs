import { chromium } from "playwright";
import { existsSync, readFileSync, readdirSync } from "node:fs";
const [root, most = "1", shot = "390-light"] = process.argv.slice(2);
const browser = await chromium.launch();
const boxes = path => readFileSync(path, "utf8").trim().split("\n").slice(1).map(line => line.split(" | ")[0].trim().split(" ").slice(1).map(Number));
const pages = readdirSync(`${root}/zoom`).filter(page => existsSync(`${root}/zoom/${page}/done`)).filter(page => {
  const [a, b] = ["chromium", "zoom"].map(name => boxes(`${root}/${name}/${page}/${shot}.txt`));
  return a.length === b.length && a.every((box, at) => box.every((value, side) => Number.isNaN(value) || Math.abs(value - b[at][side]) <= Number(most)));
});
const out = [];
await Promise.all(Array.from({ length: 3 }, async () => {
  const page = await browser.newPage();
  while (pages.length) {
    const name = pages.shift();
    const urls = ["chromium", "zoom"].map(one => `data:image/png;base64,${readFileSync(`${root}/${one}/${name}/${shot}.0.png`).toString("base64")}`);
    out.push([name, ...await page.evaluate(async urls => {
      const small = await Promise.all(urls.map(async url => {
        const image = new Image(); image.src = url; await image.decode();
        const canvas = new OffscreenCanvas(Math.floor(image.width / 16), Math.floor(image.height / 16)), pen = canvas.getContext("2d");
        pen.imageSmoothingQuality = "high"; pen.drawImage(image, 0, 0, canvas.width, canvas.height);
        return pen.getImageData(0, 0, canvas.width, canvas.height);
      }));
      const [a, b] = small, width = a.width, high = Math.min(a.height, b.height), spots = [];
      let sum = 0;
      for (let at = 0; at < width * high; at++) {
        const by = Math.max(...[0, 1, 2].map(side => Math.abs(a.data[at * 4 + side] - b.data[at * 4 + side])));
        sum += by; if (by > 20) spots.push([by, (at % width) * 8, Math.floor(at / width) * 8]);
      }
      spots.sort((one, two) => two[0] - one[0]);
      return [sum / width / high, spots.length, spots[0] ?? null];
    }, urls)]);
  }
}));
out.sort((one, two) => two[2] - one[2]);
console.log(out.length, "pages; no block over 20:", out.filter(one => one[2] === 0).length);
for (const [name, mean, count, top] of out.slice(0, 70)) console.log(name, mean.toFixed(2), count, top?.join(","));
await browser.close();
