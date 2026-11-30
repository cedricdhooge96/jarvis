// The install page `site/index.html` (plan P5, Task 13; D8, D21; board 2.1): three tabs, the tab
// of the visitor's system picked by the page's own script, the unsupported-machine line before
// the copy, and no slug of a real repository. The page's script runs here in `node:vm` with a fake
// `navigator`; it touches the document only when there is one.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const HTML = readFileSync(join(ROOT, "site/index.html"), "utf8");

/** The page's inline scripts (no `src`), run in a context with no document. */
function page() {
  const scripts = [...HTML.matchAll(/<script(?![^>]*\bsrc=)[^>]*>([\s\S]*?)<\/script>/g)].map((match) => match[1]);
  assert.equal(scripts.length, 1, "one inline script");
  const context = vm.createContext({});
  vm.runInContext(scripts[0], context);
  assert.equal(typeof context.jarvisPick, "function", "the script defines jarvisPick(navigator, hints)");
  return context;
}

const pick = (nav, hints) => JSON.parse(JSON.stringify(page().jarvisPick(nav, hints)));

/** The tab buttons: their label and the command each one shows. */
function tabs() {
  return [...HTML.matchAll(/<button\b([^>]*\brole="tab"[^>]*)>([^<]*)<\/button>/g)].map((match) => ({
    label: match[2].trim(),
    id: /\bdata-tab="([^"]+)"/.exec(match[1])?.[1],
    command: /\bdata-command="([^"]+)"/.exec(match[1])?.[1].replaceAll("&amp;", "&").replaceAll("&#39;", "'"),
  }));
}

test("the_page_has_three_tabs_each_with_its_one_line", () => {
  assert.deepEqual(tabs(), [
    { label: "Mac", id: "mac", command: "curl -fsSL __JARVIS_SITE__/install.sh | sh" },
    { label: "Linux · WSL", id: "linux", command: "curl -fsSL __JARVIS_SITE__/install.sh | sh" },
    { label: "Windows", id: "windows", command: "irm __JARVIS_SITE__/install.ps1 | iex" },
  ]);
  assert.match(HTML, /<code id="command"[^>]*>curl -fsSL __JARVIS_SITE__\/install\.sh \| sh<\/code>/, "without a script, the Mac line shows");
  assert.match(HTML, /<button[^>]*id="copy"[^>]*>Copy<\/button>/);
  assert.match(HTML, />Download the file yourself</);
  assert.match(HTML, />What the script does</);
});

test("the_page_picks_the_visitors_system", () => {
  const cases = [
    [{ userAgentData: { platform: "macOS", mobile: false }, platform: "MacIntel" }, { architecture: "arm" }, "mac"],
    [{ platform: "MacIntel", userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Safari/605.1.15" }, undefined, "mac"],
    [{ userAgentData: { platform: "Windows", mobile: false }, platform: "Win32" }, { architecture: "x86", bitness: "64" }, "windows"],
    [{ platform: "Win32", userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Firefox/140.0" }, undefined, "windows"],
    [{ platform: "Linux x86_64", userAgent: "Mozilla/5.0 (X11; Linux x86_64) Firefox/140.0" }, undefined, "linux"],
    [{ userAgentData: { platform: "Linux", mobile: false }, platform: "Linux x86_64" }, { architecture: "x86" }, "linux"],
    [{ userAgentData: { platform: "Chrome OS", mobile: false }, platform: "Linux x86_64" }, undefined, "linux"],
    [{}, undefined, "mac"],
  ];
  for (const [nav, hints, tab] of cases) {
    const got = pick(nav, hints);
    assert.equal(got.tab, tab, JSON.stringify(nav));
    assert.equal(got.unsupported, null, JSON.stringify(nav));
    assert.equal(got.phone, false, JSON.stringify(nav));
  }
});

test("the_page_names_a_machine_it_cannot_serve", () => {
  const cases = [
    [{ userAgentData: { platform: "macOS", mobile: false }, platform: "MacIntel" }, { architecture: "x86" }, "mac", "This Mac has an Intel chip. Jarvis needs a Mac with Apple silicon."],
    [{ userAgentData: { platform: "Windows", mobile: false }, platform: "Win32" }, { architecture: "arm" }, "windows", "This PC has an ARM chip. Jarvis needs Windows on x64."],
    [{ platform: "Linux aarch64", userAgent: "Mozilla/5.0 (X11; Linux aarch64) Firefox/140.0" }, undefined, "linux", "This machine has an ARM chip. Jarvis needs Linux on x86_64."],
    [{ userAgentData: { platform: "Linux", mobile: false }, platform: "Linux x86_64" }, { architecture: "arm" }, "linux", "This machine has an ARM chip. Jarvis needs Linux on x86_64."],
  ];
  for (const [nav, hints, tab, line] of cases) {
    assert.deepEqual(pick(nav, hints), { tab, unsupported: line, phone: false }, JSON.stringify(nav));
  }
});

test("a_phone_is_told_to_open_the_page_on_its_computer", () => {
  for (const nav of [
    { userAgentData: { platform: "Android", mobile: true }, platform: "Linux armv8l" },
    { platform: "Linux armv8l", userAgent: "Mozilla/5.0 (Linux; Android 15; Pixel 9) Mobile Safari/537.36" },
    { platform: "iPhone", userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) Mobile/15E148 Safari/604.1" },
  ]) {
    const got = pick(nav, { architecture: "arm" });
    assert.equal(got.phone, true, JSON.stringify(nav));
    assert.equal(got.unsupported, null, "a phone is not an unsupported computer");
  }
  assert.match(HTML, /Open this page on the computer you want Jarvis on\./);
});

test("the_page_says_unsupported_before_the_copy", () => {
  const unsupported = HTML.indexOf('id="unsupported"');
  const needs = HTML.indexOf('id="needs"');
  const command = HTML.indexOf('id="command"');
  const copy = HTML.indexOf('id="copy"');
  assert.ok(unsupported > 0 && needs > 0, "the page has the unsupported line and the needs line");
  assert.ok(unsupported < command && unsupported < copy, "the unsupported line comes before the line and its Copy");
  assert.ok(needs < command && needs < copy, "each tab's needs come before the line and its Copy");
  assert.match(HTML, /<p id="unsupported"[^>]*\bhidden\b/, "hidden until the page knows the machine");
  for (const needsLine of ["Needs a Mac with Apple silicon", "Needs Linux or WSL on x86_64", "Needs Windows 10 or 11 on x64"]) {
    assert.ok(HTML.includes(needsLine), needsLine);
  }
});

test("the_page_says_the_download_is_checked_against_the_releases_checksums", () => {
  assert.ok(HTML.includes("The download is checked against the release's checksums. Both come from GitHub over HTTPS."));
  assert.ok(HTML.includes("Checking the download… "), "board 2.2's line, as the scripts print it");
  assert.ok(!/signature/i.test(HTML), "D8: the script checks checksums, not a signature");
});

test("the_page_names_no_real_repository", () => {
  const github = [...HTML.matchAll(/github\.com\/([^"'\s<]*)/g)].map((match) => match[1]);
  assert.ok(github.length > 0, "the page links the releases");
  for (const path of github) assert.match(path, /^__JARVIS_SLUG__(?:\/|$)/, `github.com/${path}`);
  assert.ok(!/\.github\.io/.test(HTML), "the page's own address is filled at publish time");
  const placeholders = new Set(HTML.match(/__JARVIS_[A-Z]+__/g));
  assert.deepEqual([...placeholders].sort(), ["__JARVIS_SITE__", "__JARVIS_SLUG__"]);
});

test("the_page_links_its_source_code_and_names_its_licence", () => {
  assert.match(HTML, /<footer><a href="https:\/\/github\.com\/__JARVIS_SLUG__">Source code<\/a> · MIT licence<\/footer>/);
});

test("the_page_is_plain_html_and_css", () => {
  assert.ok(!/<script[^>]*\bsrc=/.test(HTML), "no script from anywhere");
  assert.ok(!/\bon[a-z]+="/.test(HTML), "no inline event attribute");
  assert.match(HTML, /<meta name="viewport" content="width=device-width, initial-scale=1">/);
});

test("the_pages_tokens_are_the_huds", () => {
  const hud = readFileSync(join(ROOT, "ui/src/index.css"), "utf8");
  const declared = (css) => new Map([...css.matchAll(/(--(?:color|font)-[a-z-]+):\s*([^;]+);/g)].map((match) => [match[1], match[2].trim()]));
  const mine = declared(HTML);
  const theirs = declared(hud);
  for (const name of ["--color-field", "--color-panel", "--color-line", "--color-text", "--color-muted", "--color-cyan", "--color-red", "--font-body", "--font-mono"]) {
    assert.ok(mine.has(name), `the page declares ${name}`);
  }
  for (const [name, value] of mine) {
    assert.equal(value, theirs.get(name), `${name} is the HUD's (ui/src/index.css)`);
  }
});

// Fix round 1 (Task 13 review I1, minors 3 to 6).

test("the_page_loads_nothing_from_another_host", () => {
  const resources = [
    ...[...HTML.matchAll(/<link\b[^>]*\bhref="([^"]+)"/g)].map((match) => match[1]),
    ...[...HTML.matchAll(/<script\b[^>]*\bsrc="([^"]+)"/g)].map((match) => match[1]),
    ...[...HTML.matchAll(/url\(\s*['"]?([^'")]+)/g)].map((match) => match[1]),
    ...[...HTML.matchAll(/@import\s+(?:url\()?\s*['"]?([^'");\s]+)/g)].map((match) => match[1]),
  ];
  for (const resource of resources) {
    assert.ok(!/^(?:[a-z]+:)?\/\//i.test(resource), `the page loads ${resource} from another host`);
  }
  assert.ok(!/<link\b[^>]*\brel="(?:preconnect|dns-prefetch|preload)"[^>]*\bhref="(?:https?:)?\/\//.test(HTML), "no hint to another host");
  assert.ok(!/<(?:iframe|img|object|embed)\b/.test(HTML), "no embedded resource");
});

test("the_pages_fonts_are_its_own_files_with_their_licence", () => {
  const urls = [...HTML.matchAll(/@font-face\s*{[^}]*url\(\s*["']?([^"')]+)/g)].map((match) => match[1]);
  assert.ok(urls.length >= 4, "Chakra Petch 400 and 600, Orbitron 600, Share Tech Mono 400");
  for (const url of urls) {
    assert.match(url, /^fonts\/[a-z0-9-]+\.woff2$/, url);
    assert.ok(existsSync(join(ROOT, "site", url)), `site/${url}`);
  }
  for (const family of ["chakra-petch", "orbitron", "share-tech-mono"]) {
    assert.ok(urls.some((url) => url.startsWith(`fonts/${family}-`)), family);
    const licence = join(ROOT, "site/fonts", `${family}-LICENSE.txt`);
    assert.ok(existsSync(licence), `the licence of ${family} beside its files`);
    assert.match(readFileSync(licence, "utf8"), /SIL Open Font License/);
  }
});

test("the_command_breaks_only_after_a_slash_or_at_a_space", () => {
  const { jarvisPieces } = page();
  for (const command of ["curl -fsSL https://owner-x.github.io/jarvis/install.sh | sh", "irm https://owner-x.github.io/jarvis/install.ps1 | iex"]) {
    const pieces = [...jarvisPieces(command)];
    assert.equal(pieces.join(""), command);
    assert.ok(pieces.length > 3, "the address may break");
    pieces.slice(0, -1).forEach((piece) => assert.match(piece, /[/ ]$/, JSON.stringify(pieces)));
    for (const word of ["install.sh", "install.ps1", "owner-x.github.io/", "-fsSL"]) {
      if (command.includes(word)) assert.ok(pieces.some((piece) => piece.includes(word)), `${word} stays whole`);
    }
  }
  assert.match(HTML, /\.box code\s*{[^}]*overflow-wrap: normal/, "the browser breaks the line only where the page allows");
});

test("each_tab_shows_its_own_terminal", () => {
  const terminals = [...HTML.matchAll(/<div class="terminal" data-terminal="([a-z]+)"([^>]*)>([\s\S]*?)<\/pre>\s*<\/div>/g)].map((match) => ({
    id: match[1],
    hidden: /\bhidden\b/.test(match[2]),
    text: match[3],
  }));
  assert.deepEqual(terminals.map((terminal) => [terminal.id, terminal.hidden]), [["mac", false], ["linux", true], ["windows", true]]);
  const want = {
    mac: ["Terminal · Mac", "for macOS (Apple silicon)", "Installing to /Applications/Jarvis.app"],
    linux: ["Terminal · Linux", "for Linux (x86_64)", "Installing to ~/.local/bin/Jarvis.AppImage"],
    windows: ["PowerShell · Windows", "for Windows (x64)", "Installing for this user… "],
  };
  for (const terminal of terminals) {
    for (const line of [...want[terminal.id], "Checking the download… ", "Done. Jarvis updates itself from now on."]) {
      assert.ok(terminal.text.includes(line), `${terminal.id}: ${line}`);
    }
  }
});

test("an_ipad_in_desktop_mode_is_told_to_open_the_page_on_its_computer", () => {
  const ipad = { platform: "MacIntel", maxTouchPoints: 5, userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Safari/605.1.15" };
  assert.deepEqual(pick(ipad), { tab: "mac", unsupported: null, phone: true });
  assert.deepEqual(pick({ ...ipad, maxTouchPoints: 0 }), { tab: "mac", unsupported: null, phone: false }, "a Mac has no touch screen");
});

test("the_tabs_follow_the_arrow_keys_home_and_end", () => {
  const { jarvisNextTab } = page();
  assert.equal(jarvisNextTab("ArrowRight", 0, 3), 1);
  assert.equal(jarvisNextTab("ArrowRight", 2, 3), 0);
  assert.equal(jarvisNextTab("ArrowLeft", 0, 3), 2);
  assert.equal(jarvisNextTab("Home", 2, 3), 0);
  assert.equal(jarvisNextTab("End", 0, 3), 2);
  assert.equal(jarvisNextTab("Enter", 1, 3), -1);
  assert.equal(jarvisNextTab("a", 1, 3), -1);
});
