import assert from "node:assert/strict";

export async function assertDecisionPage(page) {
  const decisions = await page.locator(".decision").all();
  assert.ok(decisions.length, "the decision index must contain questions");
  for (const decision of decisions) {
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
    ["d-126", "Watershed - Code Structure"],
    ["d-010", "Later - AgentPulse"],
  ]) {
    const section = page.locator("section").filter({ has: page.locator(`#${id}`) });
    assert.equal(await section.getByRole("heading", { level: 2 }).innerText(), heading);
  }
  await page.evaluate(() => {
    const ids = [...document.querySelectorAll("[id]")].map(element => element.id);
    if (new Set(ids).size !== ids.length) throw new Error("Duplicate decision anchors");
    for (const link of document.querySelectorAll('a[href^="#"]')) {
      if (!document.getElementById(link.hash.slice(1))) throw new Error("Missing " + link.hash);
    }
  });
  const url = page.url().split("#")[0];
  await page.goto(`${url}#d-010`, { waitUntil: "load" });
  const first = page.locator("#d-010");
  assert.equal(await first.locator("p").first().isVisible(), true, "direct links reveal their question");
  assert.equal(await page.locator("#d-065 p").first().isVisible(), false, "questions stay independent");
  async function addLink(id) {
    await first.locator("p").first().evaluate((paragraph, id) => {
      const link = document.createElement("a");
      link.href = "#" + id;
      link.textContent = id.toUpperCase();
      paragraph.append(" ", link);
    }, id);
    return first.getByRole("link", { name: id.toUpperCase(), exact: true });
  }
  const linkToSecond = await addLink("d-127");
  await linkToSecond.click();
  assert.equal(new URL(page.url()).hash, "#d-127", "question links update the address");
  const second = page.locator("#d-127");
  assert.equal(await second.locator("p").first().isVisible(), true, "in-page links reveal their question");
  await second.locator("summary").press("Space");
  assert.equal(await second.locator("p").first().isVisible(), false);
  await linkToSecond.click();
  assert.equal(await second.locator("p").first().isVisible(), true, "repeated links reopen a collapsed question");
  await first.locator("summary").press("Enter");
  assert.equal(await first.locator("p").first().isVisible(), false);
  await page.goBack();
  assert.equal(new URL(page.url()).hash, "#d-010", "reopening the same question adds no history entry");
  await first.locator("p").first().waitFor({ state: "visible" });
  await second.locator("summary").press("Enter");
  assert.equal(await second.locator("p").first().isVisible(), false);
  await page.goForward();
  assert.equal(new URL(page.url()).hash, "#d-127", "forward navigation restores the question address");
  await second.locator("p").first().waitFor({ state: "visible" });

  await page.goto(url);
  for (const decision of decisions) await decision.locator("summary").click();
  assert.equal(await page.locator("details[open].decision").count(), decisions.length);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1));
  await page.reload();
  await page.goto(url + "#d-010");
  await (await addLink("d-065")).press("Enter");
  await page.keyboard.press("Tab");
  assert.equal(await page.locator("#d-065 a:focus").count(), 1, "Tab continues inside the destination");
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Enter");
  assert.equal(await page.locator("#d-065 p").first().isVisible(), false, "keyboard returns to collapse control");
}
