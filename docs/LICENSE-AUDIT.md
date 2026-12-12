# Windows release licensing audit

The project remains GPL-3.0-only. The first cargo-deny run (47692184888) rejected two exact package versions because the allowlist omitted them.

- `option-ext 0.2.0`: MPL-2.0, through dirs-sys. The upstream Cargo.toml applies MPL Exhibit A to its source tree, with no secondary-license incompatibility notice in that manifest. MPL 2.0 section 3.3 permits combination with GPL-covered work when the secondary-license condition is satisfied. Preserve MPL notices and make the covered source available. See https://www.mozilla.org/en-US/MPL/2.0/combining-mpl-and-gpl/ and https://github.com/soc/option-ext.
- `webpki-roots 1.0.12`: CDLA-Permissive-2.0 certificate data, through reqwest/rustls. Its data may be distributed in a larger work, retaining the text of the agreement. See https://github.com/rustls/webpki-roots and https://cdla.dev/faq-resources/faq/.

Exceptions in deny.toml apply only to these versions. The cargo-about configuration allows those licenses for the corresponding crate names; the version-scoped deny check executes first. Changes to package versions require review.

The release is a draft. Automated license checks are not a substitute for review of actual source contents, bundled resources, third-party notices, Inno Setup licensing and GPL corresponding-source delivery. The build lockfile is tracked and included in release assets. Review changes to Cargo.lock alongside new dependencies. No proprietary OS font files are copied into the distribution.
