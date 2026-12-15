# Security policy

Report vulnerabilities privately through [GitHub Security Advisories](https://github.com/tre-systems/accreto/security/advisories/new). Include reproduction steps and the potential impact. Please keep the details out of public issues. We aim to acknowledge reports within 72 hours.

Security fixes target the latest 0.6.x release on `main` at [accreto.tre.systems](https://accreto.tre.systems/).

The simulation runs in the browser without user accounts. The [worker](worker.js) serves static assets and accepts a fixed set of anonymous [usage events](README.md#privacy). The site’s [response headers](static/_headers) define its content security policy, framing restrictions and browser permissions.
