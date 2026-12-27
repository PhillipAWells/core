# Conventions

The core rules are in the shared rules block of `AGENTS.md`. Read them first. This file adds the detail.

## Versions and tags

- Tag releases `vX.Y.Z` on `main`, following semantic versioning.
- While the major version is `0`, the project is in early alpha or beta development. In `0.x.y`, increment `x` for major breaking changes and `y` for minor additive changes and fixes.
- Tag dev releases `vX.Y.Z-dev.N` on `dev`, where `X.Y.Z` is the release being worked toward.
- After `vX.Y.Z` is released, remove the dev builds for that version and older:
  - GitHub releases and their assets: delete.
  - Container registry dev versions: delete, keeping image layers that a release shares.
  - npm dev versions: deprecate.
- Keep all Git tags and the dev builds of later versions.

## Release notes

- Generate `CHANGELOG.md` and GitHub release notes from the commit messages.

## CI

| Event | Runs |
| --- | --- |
| Push to `dev` | Checks |
| Pull request to `dev` or `main` | Checks |
| Release or dev release tag | Release |
| Push to any other work branch | Nothing |

- Treat the CI result as authoritative over a local result.
- Do not pin GitHub Actions to commit SHAs. Use major version tags (`owner/action@vN`), so that updates apply as they are released. The baseline reusable workflows are the exception: `sync` pins them.

## Publishing

- Publish npm packages under the `@pawells` scope.
- Use `--access public` for public packages and `--access restricted` for private ones.
- Use npm trusted publishing only. Do not create or store publish tokens.
- Pass the publish gate before every release or dev release tag.

### Publish gate

Do not tag until every step is done for every publishable package.

1. Check that the package exists on npm. If it does not, ask the user to publish it once by hand (suggested version `0.0.0`).
2. Give the user the `npm trust github` command that grants `release.yml` permission to publish.
3. Have the user run it and confirm with `npm trust list`. Both need two-factor authentication and npm 11.15 or later.
4. Tag within 2 days of configuring a new trusted publisher.

## Dependencies

- Configure Dependabot for `github-actions`, plus `npm` or `cargo` by project type:
  - Run weekly with `target-branch: dev`.
  - Group minor and patch updates.
  - Use the commit prefix `chore` with a scope, giving `chore(deps)`.
  - Ignore the baseline reusable workflows. Only a baseline sync changes their pin.
- Turn Dependabot alerts on and security update pull requests off.
- Fix a vulnerability through `dev`, or through a hotfix when urgent.
- Check Cargo Git dependencies on your own repositories for newer tags with `git ls-remote`, including those in `workspace.dependencies`. Report any repository you cannot read as not checked.

## Security

- Keep a `SECURITY.md` in every public repository.
- Enable secret scanning where the plan offers it.

## Repository files

- Keep `.gitignore`, `.editorconfig` and `.gitattributes` (LF line endings).
- Keep `.github/FUNDING.yml`, in private repositories too.
- Give `README.md` a title, one-line description, badges, installation, usage and license.

## Badges

Put badges under the title, and include only those that apply.

| Badge | Public | Private |
| --- | --- | --- |
| Dev checks: native workflow badge with `?branch=dev` | Yes | Yes |
| Release: native workflow badge without a branch filter | Yes | Yes |
| Latest release, npm version, license, GitHub Sponsors | shields.io | Static badges only |

## Repository settings

- Use `main` as the default branch, and keep both `main` and `dev`.
- Allow merge commits only. Delete merged branches automatically, after `dev` is protected from deletion.
- Protect `main` and `dev` from force-push and deletion, and `v*` tags from update and deletion.
- Restrict pull requests to collaborators. Disable forking where GitHub allows it.
- Make the default `GITHUB_TOKEN` read-only and do not let Actions approve pull requests.
- Do not require actions to be pinned to a commit SHA.
- Enable the Sponsor button (the Sponsorships feature). `.github/FUNDING.yml` alone does not turn it on.
- On public repositories, enable secret scanning push protection and private vulnerability reporting.
- Set a description and topics. For npm packages, keep `keywords` in `package.json` matching the topics.
- Report any setting that GitHub refuses.

## Licensing

- License public repositories `MIT`.
- Mark private repositories `UNLICENSED`, with an "All rights reserved" notice.

## Setup per clone

- Have the user run `git config core.hooksPath .githooks`.
- Have the user set the JetBrains Junie IDE guidelines path to `AGENTS.md`, once per project.
- Never enable hooks through global Git config.

## Shared files

- To change a shared file or block, change it in baseline and run `sync`.
- To take over a file, add its path to `unmanaged` in `.baseline.json`, then run `sync`.
