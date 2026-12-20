import assert from "node:assert/strict";

export async function assertDecisionPage(page) {
  const decisions = page.locator(".decision");
  const count = await decisions.count();
  assert.ok(count > 0, "the decision index must contain questions");
  for (const decision of await decisions.all()) {
    const title = await decision.locator("h3").innerText();
    const summary = decision.locator("summary");
    assert.equal(await summary.count(), 1, `${title}: missing collapse control`);
    assert.equal(await decision.locator("p").first().isVisible(), false, `${title}: starts collapsed`);
    await summary.click();
    assert.equal(await decision.locator("p").first().isVisible(), true, `${title}: opens`);
    await summary.press("Enter");
    assert.equal(await decision.locator("p").first().isVisible(), false, `${title}: closes by keyboard`);
  }

  for (const [id, heading] of [
    ["d-065", "Watershed - Shared Release Safeguards"],
    ["d-110", "M3 - Liquid"],
    ["d-010", "Later - AgentPulse"],
  ]) {
    const section = page.locator("section").filter({ has: page.locator(`#${id}`) });
    assert.equal(await section.getByRole("heading", { level: 2 }).innerText(), heading);
  }
  const anchors = await page.evaluate(() => {
    const ids = [...document.querySelectorAll("[id]")].map(element => element.id);
    return {
      unique: new Set(ids).size === ids.length,
      missing: [...document.querySelectorAll('a[href^="#"]')]
        .map(link => link.hash.slice(1)).filter(id => !document.getElementById(id)),
    };
  });
  assert.equal(anchors.unique, true, "decision anchors must be unique");
  assert.deepEqual(anchors.missing, [], "local navigation must resolve");

  const url = page.url().split("#")[0];
  await page.goto(`${url}#d-110`, { waitUntil: "load" });
  const first = page.locator("#d-110");
  assert.equal(await first.locator("p").first().isVisible(), true, "direct links reveal their question");
  assert.equal(await page.locator("#d-065 p").first().isVisible(), false, "questions stay independent");
  await first.locator("p").first().evaluate(paragraph => {
    const link = document.createElement("a");
    link.href = "#d-115";
    link.textContent = "D-115";
    paragraph.append(" ", link);
  });
  const linkToSecond = first.getByRole("link", { name: "D-115", exact: true });
  await linkToSecond.click();
  assert.equal(new URL(page.url()).hash, "#d-115", "question links update the address");
  const second = page.locator("#d-115");
  assert.equal(await second.locator("p").first().isVisible(), true, "in-page links reveal their question");
  await second.locator("summary").press("Space");
  assert.equal(await second.locator("p").first().isVisible(), false);
  await linkToSecond.click();
  assert.equal(await second.locator("p").first().isVisible(), true, "repeated links reopen a collapsed question");
  await first.locator("summary").press("Enter");
  assert.equal(await first.locator("p").first().isVisible(), false);
  await page.goBack();
  assert.equal(new URL(page.url()).hash, "#d-110", "reopening the same question adds no history entry");
  await first.locator("p").first().waitFor({ state: "visible" });
  await second.locator("summary").press("Enter");
  assert.equal(await second.locator("p").first().isVisible(), false);
  await page.goForward();
  assert.equal(new URL(page.url()).hash, "#d-115", "forward navigation restores the question address");
  await second.locator("p").first().waitFor({ state: "visible" });

  await page.goto(url, { waitUntil: "load" });
  for (const decision of await page.locator(".decision").all()) {
    await decision.locator("summary").click();
  }
  assert.equal(await page.locator("details[open].decision").count(), count, "questions can be compared side by side");
  const layout = await page.evaluate(() => ({
    width: document.documentElement.clientWidth,
    scrollWidth: document.documentElement.scrollWidth,
  }));
  assert.ok(layout.scrollWidth <= layout.width + 1, "expanded questions must fit the viewport");
}
