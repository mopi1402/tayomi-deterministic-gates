# Release

A release goes out in one go once it is asked for, never before. It publishes the plugin on GitHub and stages the npm package.

1. Work on a branch. When the Rust code changed, push the branch and wait for the Engine workflow: it commits the four builds to the branch. Pull that commit. `main` must point to a commit that holds the builds of its own code.
2. Set the version in the four manifests: `package.json`, `.claude-plugin/plugin.json`, `.claude-plugin/marketplace.json`, `.codex-plugin/plugin.json`. Name the changelog section `## X.Y.Z`.
3. One commit: `Release X.Y.Z: <what it brings>`.
4. Push the branch, and bring `main` and `beta` to that commit by fast-forward.
5. Tag `vX.Y.Z` and push the tag.
6. `gh release create vX.Y.Z --title X.Y.Z --notes-file <the changelog section> --verify-tag`.

The release starts two workflows:

- `Release` checks the builds and attaches one archive for each platform, with `SHA256SUMS`.
- `Publish` runs the whole CI, then stages `@tayomi/deterministic-gates` on npm through trusted publishing: no token exists, and none is ever added. A version with a suffix, such as a beta, is not staged.

The npm version goes live only once the owner approves it on npmjs.com with 2FA.
