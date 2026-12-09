# Security Policy

## Supported Versions

Security fixes are applied to the latest release on the `main` branch and deployed to `accreto.tre.systems`.

| Version | Supported |
| --- | --- |
| 0.6.x (`main`) | Yes |
| < 0.6.0 | No |

## Architecture & Security Surface

Accreto is a static client-side web application (Rust compiled to WebAssembly + WebGPU + vanilla HTML/CSS/JS) with no backend database, user accounts, or server-side state. Key client-side defenses include:

- Strict Content Security Policy (`default-src 'self'`, `frame-ancestors 'none'`, `X-Content-Type-Options: nosniff`) in `static/_headers`.
- Zero `unsafe` Rust code in simulation and rendering modules.
- Static lint enforcement disallowing raw `.innerHTML` assignment in `static/app.js`.
- Strict root-directory confinement in the local development server (`scripts/serve-static.mjs`).

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately through [GitHub Security Advisories](https://github.com/tre-systems/accreto/security/advisories/new). Include a clear description, reproduction steps, and potential impact. We aim to acknowledge reports within 72 hours.
