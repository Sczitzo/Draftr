# Code signing policy

Status: Windows releases are not signed yet. We plan to apply to SignPath Foundation.

<!-- After acceptance, replace the status line with:
Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).
-->

## Team roles

- Authors: [Sczitzo](https://github.com/Sczitzo)
- Reviewers: [Sczitzo](https://github.com/Sczitzo)
- Approvers: [Sczitzo](https://github.com/Sczitzo)

The reviewer checks every change from anyone else before it is merged. The approver approves each signing request by hand.

## What is signed

Once signing starts, we will sign only files that GitHub Actions built from this repository with the [Windows package workflow](.github/workflows/windows-package.yml):

- `Draftr.exe`
- `draftr-cli.exe`
- `draftr-live-input-setup.exe`
- `draftr_live_input_service.dll`

Each one carries the product name Draftr and the version of the release. Third-party files, such as the speech runtime, stay as their makers published them.

## Where the files come from

Up to 1.30.0, the Windows downloads were packaged on the developer's PC. From the next version on, GitHub Actions builds Draftr's own Windows programs and the ZIPs from the tagged source, and each release page links to the run that built them. The developer's PC adds only `update-manifest.json`, which holds the separate signature that Draftr checks before it installs an update.

## Privacy policy

See [PRIVACY.md](PRIVACY.md).
