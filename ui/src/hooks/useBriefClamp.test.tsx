import { render, screen, waitFor } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import { unmountAll } from "../components/test-support";
import { useBriefClamp } from "./useBriefClamp";

afterEach(unmountAll);

const LONG =
  "The run list has no way to export its rows. The issue asks for an Export button above the table. The button downloads the visible rows as a CSV file. The file keeps the column order of the table.";

function Brief({ text, width }: { text: string; width: number }) {
  const ref = useRef<HTMLParagraphElement>(null);
  const isCut = useBriefClamp(ref, text, false);
  return (
    <div style={{ width }}>
      <p ref={ref} className="line-clamp-3">
        {text}
      </p>
      <output>{isCut ? "cut" : "whole"}</output>
    </div>
  );
}

test("useBriefClamp says whether the three-line clamp cuts the text, and measures again on a resize", async () => {
  const { rerender } = render(<Brief text={LONG} width={200} />);
  await waitFor(() => expect(screen.getByRole("status").textContent).toBe("cut"));

  rerender(<Brief text="Fix the date picker." width={200} />);
  await waitFor(() => expect(screen.getByRole("status").textContent).toBe("whole"));

  rerender(<Brief text={LONG} width={2000} />);
  await waitFor(() => expect(screen.getByRole("status").textContent).toBe("whole"));

  rerender(<Brief text={LONG} width={200} />);
  await waitFor(() => expect(screen.getByRole("status").textContent).toBe("cut"));
});
