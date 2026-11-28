# Rights and provenance review

## Scope and status

V19 is experimental compatibility-layer research. This document records a limited repository inventory, not a legal opinion, clean-room certification, or guarantee against a complaint. The project must comply with applicable copyright and anti-circumvention law and GitHub's policies.

At commit 4860506e4c1bb794f80097b4e35a0851d3a7feb5, a recursive Git tree inventory found 298 tracked blobs. No executable, game archive, screenshot, or texture files were identified by extension; the GitHub releases list was empty. This was not a full review of every source line, historical commit, branch, issue attachment, dependency or upstream licence.

## Open rights concern

| Item | Evidence | Status |
| --- | --- | --- |
| BCPack format tables | `crates/victory-formats/src/bcpack-tables.bin`, 77,982 bytes, Git blob `1e548501764588b06e2ed47aa7fed263cd797f3b` | Inherited exception; source and redistribution authorization require verification |
| Upstream code | VIctory / foxhound / VIctory-NVIDIA; credits and GPL licence retained | Preserve notices; review individual contributions and third-party dependencies |
| Title-specific interoperability code | Existing source and tests | Requires qualified review of provenance and applicable law; no blanket legal conclusion |

The BCPack exception is a technical decision by an upstream maintainer, not evidence of permission. Do not treat it as GPL-covered. Do not expand, copy into another format, or distribute a binary built with disputed material until rights are established. Seek qualified legal advice; if redistribution cannot be justified, remove or replace it with a lawfully sourced implementation, then address affected historical objects and releases with GitHub as appropriate. No attempt should be made to bypass an enforcement decision.

## Publication rules

- Accept only original work or contributions with documented redistribution rights and appropriate licence notices.
- Do not upload or link to unauthorized copies of titles, game assets, SDK files, leaked source, keys, or instructions for defeating access controls.
- Use synthetic test cases and legally obtained materials within the scope permitted by law; keep private files and raw captures out of Git.
- Treat logs and screenshots as potentially containing proprietary or personal information. Report numerical aggregates and redact before sharing any allowed excerpts.
- A technical asset scan cannot establish legal provenance. Review new code and dependencies before publication.
- For a credible rights complaint, stop distributing affected material, investigate, respond through GitHub's process and consult counsel. Do not repost removed material elsewhere to avoid enforcement.

Official reference: https://docs.github.com/en/site-policy/content-removal-policies/dmca-takedown-policy

## Maintainer checklist

Enable rulesets blocking branch deletion and force pushes on main and viper-v10-baseline, require reviewed pull requests and passing checks, and use two-factor authentication. Keep an access-controlled backup of material you have the right to retain for ordinary disaster recovery. GitHub's administrative settings must be configured by the account owner; this document does not enable them.
