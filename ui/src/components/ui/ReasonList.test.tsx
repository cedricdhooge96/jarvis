import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { ReasonList } from "./ReasonList";

afterEach(unmountAll);

test("ReasonList is an alert listing each reason, repeats included, in order", () => {
  render(<ReasonList reasons={["two hosts are named globex", "the list has no local host", "two hosts are named globex"]} data-part="host-reasons" />);
  const alert = screen.getByRole("alert");
  expect(alert.dataset["part"]).toBe("host-reasons");
  expect([...alert.querySelectorAll("ul > li")].map((item) => item.textContent)).toEqual([
    "two hosts are named globex",
    "the list has no local host",
    "two hosts are named globex",
  ]);
});

test("ReasonList renders nothing without a reason", () => {
  render(<ReasonList reasons={[]} data-part="host-reasons" />);
  expect(document.querySelector("[data-part=host-reasons]")).toBeNull();
});
