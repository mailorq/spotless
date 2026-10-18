# 0004 Frontend toolchain versions

Date verified: 2026-10-18 (npm registry metadata; no install was run because Node.js is not present on the machine)

## Finding

- typescript `latest` is 7.0.2, but typescript-eslint 8.71.2 declares peer `typescript >=4.8.4 <6.1.0` and eslint `^8.57 || ^9 || ^10`. TypeScript 7 is therefore outside the supported range.
- Latest 6.x release is 6.0.3.
- eslint 10.13.0 requires Node `^20.19.0 || ^22.13.0 || >=24`.
- vite 8.3.4 requires Node `^20.19.0 || >=22.12.0`. @vitejs/plugin-react 6.1.2 requires vite ^8.
- vitest 5.0.5 requires Node `^22.12.0 || ^24.0.0 || >=26.0.0` and supports vite 6, 7, 8.
- Node.js LTS is 24.22.0 (Krypton).

## Decision

- Pin typescript to 6.0.3 until typescript-eslint supports 7.x.
- Use Node.js 24 LTS for development and CI.
- Run the real lint, typecheck, build and test pass on an empty scaffold in stage 1 once Node is installed.

## Sources

- https://registry.npmjs.org/typescript-eslint/latest
- https://registry.npmjs.org/typescript
- https://registry.npmjs.org/vite/latest
- https://registry.npmjs.org/vitest/latest
- https://nodejs.org/dist/index.json
