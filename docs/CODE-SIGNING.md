# Code signing policy

**Status, 28 December 2026: CircuitForge releases are not signed yet.** We plan to apply to SignPath Foundation. If the project is accepted, this line replaces the status:

> Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org)

## Roles

| Role | Who |
|---|---|
| Authors: may change the source code | [kirthivasan-mr](https://github.com/kirthivasan-mr) |
| Reviewers: check every change from anyone else | [kirthivasan-mr](https://github.com/kirthivasan-mr) |
| Approvers: approve each release for signing | [kirthivasan-mr](https://github.com/kirthivasan-mr) |

Everyone with a role must use two-factor login on GitHub and SignPath.

## How a release is made

1. A version tag such as `v0.4.13` starts [release.yml](../.github/workflows/release.yml) on a computer run by GitHub.
2. It checks that the tag and the version in the source agree, runs the Rust tests and builds `CircuitForge.exe` from the source code in this repository.
3. Once signing is set up, an approver allows the signature by hand, first for the program and then for the setup that contains it.
4. The files go into a draft release. A maintainer looks at it and publishes it.

Only `CircuitForge.exe` and `CircuitForge-Setup-<version>.exe` are signed. Both carry the product name CircuitForge and the version of the release. KiCad and Inno Setup are downloaded for the build in fixed versions and compared with their checksums.

`CircuitForge.exe` contains Microsoft's `WebView2Loader.dll` as an unchanged file. See [THIRD-PARTY.txt](../THIRD-PARTY.txt).

## Privacy

See the [privacy policy](PRIVACY.md).

## Report a problem

If a signed file looks wrong or harmful, open an [issue](https://github.com/kirthivasan-mr/circuitforge/issues) and write to support@signpath.io.

## Setting up signing (for maintainers)

The signing steps are skipped until these are set in the GitHub repository settings under **Secrets and variables, Actions**:

| Kind | Name | Value |
|---|---|---|
| Variable | `SIGNPATH_ORGANIZATION_ID` | The organization ID from SignPath |
| Variable | `SIGNPATH_PROJECT` | The project slug |
| Variable | `SIGNPATH_POLICY` | The signing policy slug |
| Secret | `SIGNPATH_API_TOKEN` | A token of a user who may submit |

In SignPath, add two artifact configurations with the slugs `program` and `setup`. Each is a ZIP file with one signed `.exe` in it, restricted to the product name `CircuitForge`.
