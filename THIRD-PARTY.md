# Third-party components

SynapseCitySOS source is Apache-2.0. Dependencies are installed unmodified
from public registries and remain under their upstream licenses.

| Component family | License | Use |
|---|---|---|
| Node.js, TypeScript, Express, `@synapsedx/capabilities` | Apache-2.0/MIT/ISC/BSD | Emergency API |
| Rust, Axum, Tokio, Hyper, Reqwest | Apache-2.0/MIT | Public gateway (`apps/gateway`, `Cargo.lock`) |
| React, Vite, Tailwind, TanStack | MIT | Emergency operations console |
| Leaflet, MapLibre, Turf | BSD-2-Clause/BSD-3-Clause/MIT | Hazard maps and geospatial tools |
| Font Awesome Free icon packages | `(CC-BY-4.0 AND MIT)` | UI icons; attribution is shown in the console footer |
| Lightning CSS | MPL-2.0 | Web and mobile build tooling; full text in `licenses/MPL-2.0.txt` |
| node-forge | `BSD-3-Clause OR GPL-2.0` | Mobile build dependency; SynapseCitySOS uses the BSD-3-Clause choice |
| Mobile Sharp/libvips | LGPL-3.0-or-later (plus package terms) | Development-only mobile asset tooling; not bundled at runtime |

The release does not bundle `node_modules`; `npm ci` resolves the exact
versions recorded in `package-lock.json`. No GPL, AGPL, LGPL, SSPL, RSAL,
BUSL, Hippocratic, Commons-Clause, PolyForm, Elastic or other source-available
dependency is part of a runtime or release artifact. Development-only mobile
asset tooling includes LGPL Sharp/libvips and is disclosed above. Run
`npm ls --all` before changing dependencies and keep every dependency
unmodified.

MPL-2.0 source availability for Lightning CSS is described in
[`licenses/SOURCE-OFFER.md`](licenses/SOURCE-OFFER.md). Concise notices are in
[`licenses/THIRD-PARTY-NOTICES.txt`](licenses/THIRD-PARTY-NOTICES.txt), and the
full CC-BY-4.0, BSD-3-Clause, and MPL-2.0 texts are under `licenses/`.
Dual-license choices are recorded in
[`licenses/LICENSE-CHOICES.md`](licenses/LICENSE-CHOICES.md).
