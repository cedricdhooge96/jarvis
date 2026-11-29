import { render, screen } from "@testing-library/react";
import { page } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { StateWord } from "./StateWord";

afterEach(unmountAll);

test("StateWord reads in the display face, in its tone, and 12px on the phone", async () => {
  const size = [window.innerWidth, window.innerHeight] as const;
  render(
    <p>
      <StateWord tone="plain">STANDBY</StateWord>
      <StateWord tone="held">PAUSED</StateWord>
      <StateWord tone="working">WORKING</StateWord>
      <StateWord tone="attention">WAITING</StateWord>
      <StateWord tone="muted" data-part="state">
        OFFLINE
      </StateWord>
    </p>,
  );
  const look = (text: string) => getComputedStyle(screen.getByText(text));
  try {
    await page.viewport(1440, 900);
    expect(look("STANDBY").fontFamily).toContain("Orbitron");
    expect([look("STANDBY").fontSize, look("STANDBY").fontWeight]).toEqual(["14px", "500"]);
    // `plain` keeps the text colour of its parent.
    expect(look("STANDBY").color).toBe(getComputedStyle(screen.getByText("STANDBY").parentElement!).color);
    expect(look("WAITING").color).toBe("rgb(242, 184, 75)");
    expect(look("OFFLINE").color).toBe("rgb(143, 166, 186)");
    // PAUSED (D6): the word of work Jarvis holds, the held cell's word colour.
    expect(look("PAUSED").color).toBe("rgb(143, 166, 186)");
    // WORKING (board 5.1): Jarvis acts, in cyan.
    expect(look("WORKING").color).toBe("rgb(79, 216, 255)");
    expect(screen.getByText("OFFLINE").dataset["part"]).toBe("state");

    await page.viewport(390, 844);
    expect(look("STANDBY").fontSize).toBe("12px");
  } finally {
    await page.viewport(...size);
  }
});
