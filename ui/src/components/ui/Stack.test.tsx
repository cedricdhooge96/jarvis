import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Cluster, Stack } from "./Stack";

afterEach(unmountAll);

test("a Stack is a column; its gap is one of three, none by default", () => {
  render(
    <>
      <Stack data-testid="none">
        <span>a</span>
        <span>b</span>
      </Stack>
      <Stack gap="tight" data-testid="tight" />
      <Stack gap="normal" data-testid="normal" />
      <Stack gap="loose" data-testid="loose" />
    </>,
  );

  const look = (id: string) => {
    const style = getComputedStyle(screen.getByTestId(id));
    return [style.display, style.flexDirection, style.rowGap];
  };
  expect(look("none")).toEqual(["flex", "column", "normal"]);
  expect(look("tight")[2]).toBe("4px");
  expect(look("normal")[2]).toBe("8px");
  expect(look("loose")[2]).toBe("12px");
});

test("a Cluster wraps its parts on one line's centre, 8px apart", () => {
  render(<Cluster data-testid="cluster" />);

  const style = getComputedStyle(screen.getByTestId("cluster"));
  expect([style.display, style.flexWrap, style.alignItems, style.columnGap]).toEqual(["flex", "wrap", "center", "8px"]);
});

test("a spaced Cluster is board 3.6's tools row: its links 16px apart, its rows 8px", () => {
  render(<Cluster look="spaced" data-testid="cluster" />);

  const style = getComputedStyle(screen.getByTestId("cluster"));
  expect([style.columnGap, style.rowGap]).toEqual(["16px", "8px"]);
});

test("a Stack with inset row takes a setting row's inset (parity M8)", () => {
  render(
    <Stack inset="row" data-testid="inset">
      <p>line</p>
    </Stack>,
  );
  const style = getComputedStyle(screen.getByTestId("inset"));
  expect([style.paddingLeft, style.paddingTop]).toEqual(["12px", "10px"]);
});

test("a Cluster's Name starts its line at one width, so the parts after it line up row under row", () => {
  render(
    <>
      <Cluster look="ruled">
        <Cluster.Name>This machine</Cluster.Name>
      </Cluster>
      <Cluster look="ruled">
        <Cluster.Name>Build box</Cluster.Name>
      </Cluster>
    </>,
  );

  const [first, second] = [screen.getByText("This machine"), screen.getByText("Build box")];
  expect(first.dataset.part).toBe("cluster-name");
  expect([getComputedStyle(first).width, getComputedStyle(first).fontSize]).toEqual(["120px", "14px"]);
  expect(getComputedStyle(second).width).toBe(getComputedStyle(first).width);
});
