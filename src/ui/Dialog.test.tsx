// SPDX-License-Identifier: GPL-3.0-or-later
import { render, screen } from "@testing-library/react";
import { Dialog } from "./Dialog";

function Page({ open, opener }: { open: boolean; opener: boolean }) {
  return (
    <>
      <main id="main" tabIndex={-1}>
        {opener && <button type="button">Open</button>}
      </main>
      <Dialog open={open} onClose={() => {}} labelledBy="title">
        <h2 id="title">Title</h2>
        <button type="button" data-autofocus>
          Close
        </button>
      </Dialog>
    </>
  );
}

describe("Dialog", () => {
  it("gives the focus to the page when what opened it is gone", () => {
    const { rerender } = render(<Page open={false} opener />);
    screen.getByRole("button", { name: "Open" }).focus();
    rerender(<Page open opener />);
    expect(screen.getByRole("button", { name: "Close" })).toHaveFocus();
    rerender(<Page open opener={false} />);
    rerender(<Page open={false} opener={false} />);
    expect(screen.getByRole("main")).toHaveFocus();
  });
});
