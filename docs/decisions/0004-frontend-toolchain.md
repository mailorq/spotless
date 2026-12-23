# 0004 Frontend toolchain versions

Date verified: 2026-12-23 for typescript, typescript-eslint, eslint and vite, 2026-10-18 for the rest (npm registry metadata); typecheck, lint, test and build pass with Node.js 24.20.0

## Finding

- typescript `latest` is 7.1.2, but typescript-eslint 8.77.0 declares peer `typescript >=4.8.4 <6.1.0` and eslint `^8.57 || ^9 || ^10`. TypeScript 7 is therefore outside the supported range.
- Latest 6.x release is 6.0.3.
- eslint 10.17.0 requires Node `^20.19.0 || ^22.13.0 || >=24`.
- vite 8.3.7 requires Node `^20.19.0 || >=22.12.0`. @vitejs/plugin-react 6.1.2 requires vite ^8.
- vitest 5.0.5 requires Node `^22.12.0 || ^24.0.0 || >=26.0.0` and supports vite 6, 7, 8.
- jsdom 30.1.3 requires Node `^22.22.2 || ^24.15.0 || >=26`; license-checker-rseidelsohn 5.0.1 requires Node `>=24` and npm `>=11`. The intersection of all dependency engine ranges is therefore `^24.15.0 || >=26` with npm 11 or newer (bundled with Node 24).
- Node.js LTS is 24.22.0 (Krypton); the project requires `^24.15.0 || >=26` in `engines` with `engine-strict`.

## Decision

- Pin typescript to 6.0.3 until typescript-eslint supports 7.x. Confirmed in practice: typescript-eslint 8.77.0 runs with TypeScript 6.0.3.
- Use Node.js 24 LTS for development and CI.
- The full pass (typecheck, lint, test, license check, build) runs in CI on every pull request.

## Sources

- https://registry.npmjs.org/typescript-eslint/latest
- https://registry.npmjs.org/typescript
- https://registry.npmjs.org/vite/latest
- https://registry.npmjs.org/vitest/latest
- https://nodejs.org/dist/index.json
