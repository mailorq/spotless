// SPDX-License-Identifier: GPL-3.0-or-later
import { render } from "@testing-library/react";
import { useLead } from "./useLead";

/** What the lead shows is its height in pixels; jsdom does no layout. */
function List({ lead }: { lead: string }) {
  const { leadRef, height } = useLead(lead);
  return (
    <div data-testid="scroller" data-height={height}>
      <div ref={leadRef}>{lead}</div>
    </div>
  );
}

describe("useLead", () => {
  beforeEach(() => {
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      return Number(this.textContent);
    });
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("keeps the rows in sight where they are when the lead grows or shrinks above them", () => {
    const { getByTestId, rerender } = render(<List lead="300" />);
    const scroller = getByTestId("scroller");
    expect(scroller.dataset.height).toBe("300");
    scroller.scrollTop = 1000;
    rerender(<List lead="500" />);
    expect(scroller.scrollTop).toBe(1200);
    rerender(<List lead="100" />);
    expect(scroller.scrollTop).toBe(800);
    expect(scroller.dataset.height).toBe("100");
  });

  it("does not scroll while the lead is still in sight", () => {
    const { getByTestId, rerender } = render(<List lead="300" />);
    const scroller = getByTestId("scroller");
    scroller.scrollTop = 120;
    rerender(<List lead="500" />);
    expect(scroller.scrollTop).toBe(120);
  });
});
