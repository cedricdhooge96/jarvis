import { render } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { RoomLine } from "./RoomLine";

afterEach(unmountAll);

const RED = "rgb(255, 90, 102)";

test("the part under its floor is red, the other not; the note says why under it", () => {
  const { container } = render(
    <>
      <RoomLine disk="8 GB free" memory="5.2 GB memory free" low="disk" />
      <RoomLine.Note>Free disk is under the floor (10 GB).</RoomLine.Note>
    </>,
  );
  const part = (name: string) => container.querySelector<HTMLElement>(`[data-part=${name}]`)!;
  expect(part("room").textContent).toBe("Room8 GB free · 5.2 GB memory free");
  expect(getComputedStyle(part("room-disk")).color).toBe(RED);
  expect(getComputedStyle(part("room-memory")).color).not.toBe(RED);
  expect(part("room-note").textContent).toBe("Free disk is under the floor (10 GB).");
});

test("memory under its floor reds the memory; no read shows the disk words alone", () => {
  const { container } = render(
    <>
      <RoomLine disk="40 GB free" memory="1.2 GB memory free" low="memory" data-machine="a" />
      <RoomLine disk="Not read yet" memory={null} low={null} data-machine="b" />
    </>,
  );
  expect(getComputedStyle(container.querySelector("[data-machine=a] [data-part=room-memory]")!).color).toBe(RED);
  const unread = container.querySelector("[data-machine=b]")!;
  expect(unread.textContent).toBe("RoomNot read yet");
  expect(unread.querySelector("[data-part=room-memory]")).toBeNull();
});

test("`ruled`: its own row under a 1px rule (board 3.9's unticked machine); `inline` has none", () => {
  const { container } = render(
    <>
      <RoomLine disk="310 GB free" memory="6.4 GB memory free" low={null} look="ruled" data-machine="ruled" />
      <RoomLine disk="310 GB free" memory="6.4 GB memory free" low={null} data-machine="inline" />
    </>,
  );
  expect(getComputedStyle(container.querySelector("[data-machine=ruled]")!).borderTopWidth).toBe("1px");
  expect(getComputedStyle(container.querySelector("[data-machine=inline]")!).borderTopWidth).not.toBe("1px");
});
