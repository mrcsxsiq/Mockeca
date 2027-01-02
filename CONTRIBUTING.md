# Contributing

Outside code contributions are not accepted for now. Bug reports and feature requests are welcome as issues.

## Branches

| Branch | For | Starts from | Goes into | Merged with |
|---|---|---|---|---|
| `develop` | Day-to-day work. The default branch. | | | |
| `main` | Released code, nothing else. | | | |
| `feature/<issue>-<short-name>` | One issue. | `develop` | `develop` | Squash |
| `release/X.Y.Z` | Preparing a version. | `develop` | `main` | Merge commit |
| `hotfix/X.Y.Z` | An urgent fix. | `main` | `main` | Merge commit |
| `main` | Bringing a release or fix back. | | `develop` | Merge commit |

`main` and `develop` only change through pull requests, with the checks green, the approvals in place and no open thread. When the review bot approves, it also comments with a picture; a new commit drops the approval, and the picture of that comment is turned grey and crossed out. Every other branch is deleted after it is merged.

## Pull requests

One issue per pull request. Titles follow [Conventional Commits](https://www.conventionalcommits.org). Link the issue with `Closes #N` and tick the checklist; a release and the merge back into `develop` need neither.

## Releases

1. Create `release/X.Y.Z` from `develop` and run `scripts/set-version.sh X.Y.Z`.
2. Open a pull request into `main` and merge it with a merge commit.
3. Push the tag `vX.Y.Z` on `main`, or run the Release workflow on `main` with the version, which creates the tag.
4. A maintainer approves the run. Nothing is built or published before that.
5. Open a pull request from `main` into `develop` and merge it with a merge commit.

The workflow builds the disk image, opens it on macOS 15 and publishes the release with notes from the merged pull requests. A release with an unsigned disk image is marked as a pre-release.

A hotfix follows steps 2 to 5 from its own branch.
