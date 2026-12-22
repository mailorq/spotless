// SPDX-License-Identifier: GPL-3.0-or-later
import { resolve } from "node:path";
import { ESLint } from "eslint";
import { beforeAll, describe, expect, it } from "vitest";

const eslint = new ESLint({ cwd: process.cwd() });

const SINK_RULES = new Set(["no-restricted-syntax", "no-eval", "no-implied-eval", "no-new-func"]);

async function problems(code, file = "src/probe.tsx") {
  const [result] = await eslint.lintText(code, { filePath: resolve(process.cwd(), file) });
  return result.messages.map((message) => message.ruleId).filter((rule) => SINK_RULES.has(rule));
}

// The first lint reads the types of the whole project.
beforeAll(() => problems(""), 60_000);

describe("HTML and code sinks in the frontend", () => {
  it.each([
    ["innerHTML", "document.body.innerHTML = value;"],
    ["a computed innerHTML", 'document.body["innerHTML"] = value;'],
    ["outerHTML", "node.outerHTML = value;"],
    ["insertAdjacentHTML", 'node.insertAdjacentHTML("beforeend", value);'],
    ["setHTMLUnsafe", "node.setHTMLUnsafe(value);"],
    ["createContextualFragment", "range.createContextualFragment(value);"],
    ["document.write", "document.write(value);"],
    ["document.writeln", "document.writeln(value);"],
    ["srcdoc", "frame.srcdoc = value;"],
    ["an object with innerHTML", "Object.assign(node, { innerHTML: value });"],
    ["an object with a quoted srcdoc", 'Object.assign(frame, { "srcdoc": value });'],
    ["dangerouslySetInnerHTML", "const view = <div dangerouslySetInnerHTML={{ __html: value }} />;"],
    ["srcDoc", "const view = <iframe srcDoc={value} />;"],
    ["eval", "eval(value);"],
    ["a string timer", 'setTimeout("work()", 10);'],
    ["the Function constructor", "new Function(value);"],
  ])("rejects %s", async (_, code) => {
    expect(await problems(code)).not.toEqual([]);
  });

  it("still rejects focused tests in test files", async () => {
    expect(await problems("it.only('x', () => {});", "src/probe.test.tsx")).toContain("no-restricted-syntax");
  });

  it("accepts text rendering and unrelated writes", async () => {
    const code = [
      "const view = <p>{title}</p>;",
      "node.textContent = title;",
      "stream.write(chunk);",
      "const name = { title };",
    ].join("\n");
    expect(await problems(code)).toEqual([]);
  });
});
