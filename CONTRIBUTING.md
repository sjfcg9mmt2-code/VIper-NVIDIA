# Contributing to VIper-NVIDIA

Before opening a pull request, read [asset policy](docs/asset-policy.md) and [rights review](docs/rights-review.md).

Submit only material you created or have permission to redistribute under the applicable licence. Identify the origin, licence and relevant upstream commits of imported code. Preserve attribution and notices. Do not include game files, extracted proprietary material, SDK redistributions, keys, unauthorized download links, screenshots or unredacted runtime captures.

Install the existing repository checks:

```
cargo xtask install-hooks
cargo xtask policy
```

Run the appropriate tests, use synthetic fixtures, and describe what was actually validated. A passing asset-policy check is necessary but not proof of copyright clearance. New exceptions to the asset policy require documented rights and maintainer review.

For potential copyright, licensing or security concerns, use GitHub's reporting mechanisms or contact the maintainer without attaching disputed material or credentials. Credible concerns will be investigated, not concealed.
