// SPDX-License-Identifier: GPL-3.0-or-later

export const ALLOWED = new Set([
  "0BSD",
  "Apache-2.0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "BlueOak-1.0.0",
  "CC0-1.0",
  "ISC",
  "MIT",
  "MIT-0",
  "MPL-2.0",
  "OFL-1.1",
  "Unicode-3.0",
  "Zlib",
]);

function tokenize(expression) {
  return expression.match(/\(|\)|[^\s()]+/g) ?? [];
}

// Evaluates an SPDX expression: OR needs one satisfied branch, AND needs all branches, every identifier must be allowed.
export function isAllowed(expression, allowed = ALLOWED) {
  if (typeof expression !== "string" || expression.includes("*") || expression === "UNKNOWN") {
    return false;
  }
  const tokens = tokenize(expression);
  let position = 0;

  const peek = () => tokens[position];
  const next = () => tokens[position++];

  function atom() {
    const token = next();
    if (token === undefined || token === ")" || token === "AND" || token === "OR" || token === "WITH") {
      throw new Error("unexpected token");
    }
    if (token === "(") {
      const value = or();
      if (next() !== ")") {
        throw new Error("missing parenthesis");
      }
      return value;
    }
    let id = token;
    if (peek() === "WITH") {
      next();
      const exception = next();
      if (exception === undefined) {
        throw new Error("missing exception");
      }
      id = `${token} WITH ${exception}`;
    }
    return allowed.has(id);
  }

  function and() {
    let value = atom();
    while (peek() === "AND") {
      next();
      const right = atom();
      value = value && right;
    }
    return value;
  }

  function or() {
    let value = and();
    while (peek() === "OR") {
      next();
      const right = and();
      value = value || right;
    }
    return value;
  }

  try {
    const result = or();
    return position === tokens.length && result;
  } catch {
    return false;
  }
}

export function findViolations(report, allowed = ALLOWED) {
  const violations = [];
  for (const [name, info] of Object.entries(report)) {
    const declared = info.licenses;
    const ok = Array.isArray(declared)
      ? declared.length > 0 && declared.every((entry) => isAllowed(entry, allowed))
      : isAllowed(declared, allowed);
    if (!ok) {
      violations.push(`${name}: ${JSON.stringify(declared)}`);
    }
  }
  return violations;
}
