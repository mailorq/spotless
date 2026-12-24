// SPDX-License-Identifier: GPL-3.0-or-later
import { act, render } from "@testing-library/react";
import { useKeptFocus } from "./keptFocus";

/** Changes the page and lets the observer see it, which it does before anything is painted. */
const change = (edit: () => void) => act(async () => edit());
const byId = (id: string) => document.getElementById(id)!;

function show(html: string) {
  function Page() {
    useKeptFocus();
    return <div dangerouslySetInnerHTML={{ __html: html }} />;
  }
  return render(<Page />);
}

const PAGE = `
  <nav id="nav"><div role="listbox" id="list">
    <div role="option" id="a" tabindex="-1"></div><div role="option" id="b" tabindex="0"></div>
  </div></nav>
  <main id="main" tabindex="-1"><section><button id="retry"></button><button id="other"></button></section></main>
  <section id="player" tabindex="-1"><button id="previous"></button></section>
  <dialog id="dialog" open><button id="close"></button><div id="step"><button id="stop"></button></div></dialog>`;

describe("the kept focus", () => {
  it("goes to the tab stop of the list whose entry is gone", async () => {
    show(PAGE);
    byId("a").focus();
    await change(() => byId("a").remove());
    expect(byId("b")).toHaveFocus();
  });

  it("goes to the closest thing around that can have it", async () => {
    show(PAGE);
    byId("retry").focus();
    await change(() => byId("retry").remove());
    expect(byId("main")).toHaveFocus();
    byId("b").focus();
    await change(() => byId("nav").remove());
    expect(byId("main")).toHaveFocus();
  });

  it.each([
    ["disabled", "previous", "previous", "player"],
    ["made inert with what is around it", "b", "nav", "main"],
  ])("leaves an element that is %s", async (how, focused, changed, next) => {
    show(PAGE);
    byId(focused).focus();
    await change(() => byId(changed).setAttribute(how === "disabled" ? "disabled" : "inert", ""));
    expect(byId(next)).toHaveFocus();
  });

  it("stays inside an open dialog, on what the step is for", async () => {
    show(PAGE);
    byId("stop").focus();
    await change(() => byId("stop").remove());
    expect(byId("close")).toHaveFocus();
    await change(() => {
      byId("step").innerHTML = `<button id="done" data-autofocus></button>`;
      byId("close").remove();
    });
    expect(byId("done")).toHaveFocus();
  });

  it("does not look for a place in a dialog that has closed", async () => {
    show(PAGE);
    byId("stop").focus();
    await change(() => {
      byId("dialog").removeAttribute("open");
      byId("stop").remove();
    });
    expect(byId("main")).toHaveFocus();
  });

  it("does not take the focus from where it was moved, nor bring back what the user gave up", async () => {
    show(PAGE);
    byId("retry").focus();
    await change(() => {
      byId("retry").remove();
      byId("other").focus();
    });
    expect(byId("other")).toHaveFocus();
    await act(async () => byId("other").blur());
    await change(() => byId("other").remove());
    expect(document.body).toHaveFocus();
  });

  it("waits for the open view when there is none yet", async () => {
    show(PAGE);
    byId("retry").focus();
    await change(() => byId("main").remove());
    expect(document.body).toHaveFocus();
    await change(() => byId("nav").insertAdjacentHTML("afterend", `<main id="main" tabindex="-1"></main>`));
    expect(byId("main")).toHaveFocus();
  });
});
