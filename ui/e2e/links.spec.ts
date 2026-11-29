import { devHook, expect, test } from "./support";

const URL_OF_PR = "https://github.com/acme/demo/pull/5072";

// The selected Item's links are the Item panel's: the test adds one to Item 101 and follows it.
test("a link click opens the link outside the HUD, not as a page navigation", async ({ page, context, hud }) => {
  // No fixture holds an https link (`Links` shows only those), so the test adds one. The new
  // page is answered locally, so the test needs no network.
  await context.route("https://github.com/**", (route) => route.fulfill({ contentType: "text/html", body: "<title>PR</title>" }));
  await hud.open("working");
  await devHook(page, "apply", { items: { "acme-demo-101": { links: [{ label: "PR #5072 (open)", url: URL_OF_PR }] } } });
  await page.getByTestId("hex-acme-demo-101").click();
  const badge = page.getByRole("link", { name: "PR #5072 (open)" }).first();
  await expect(badge).toHaveAttribute("href", URL_OF_PR);
  const hudUrl = page.url();

  // Outside Tauri, `openLink` falls back to `window.open(…, "noopener")`: a popup, not a navigation.
  const popup = page.waitForEvent("popup");
  await badge.click();

  await expect.poll(async () => (await popup).url()).toBe(URL_OF_PR);
  expect(page.url()).toBe(hudUrl);
  await expect(page.locator("[data-hud]")).toBeVisible();
});
