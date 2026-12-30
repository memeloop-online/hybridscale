# Releasing Hybridscale

CI checks formatting, Clippy and tests on pull requests and pushes to `main`.
Both build the Linux amd64 archive for `x86_64-unknown-linux-musl`, check
for static linking and run the archived binary's `--version` and offline
`hat` command as a non-root user on clean Alpine and Ubuntu images.
Only `main` pushes upload the archive and its SHA-256 file for promotion.
Promotion uses GitHub's built-in token and never builds or deploys anything.

1. Merge the reviewed version and lockfile changes. Use a GitHub milestone
   titled exactly `v0.1.0` for package version `0.1.0` (adjust both together).
2. Choose the successful `main` push for that version. Use its **databaseId**
   as the run ID, not the run number.

   ```sh
   gh run list --workflow ci.yml --branch main --event push --status success \
     --json databaseId,headSha,displayTitle
   ```

3. Exercise that archive against the roadmap criteria, record sanitized
   evidence in the tracking issue and close the milestone. Prepare English
   release notes including the CI run, archive SHA-256, coverage and limitations.
4. From the repository, tag that exact commit and dispatch promotion on `main`.
   If the annotated tag is already published, skip the tag and push commands.

   ```sh
   tag=v0.1.0
   run_id=123456789 # Replace with the selected databaseId
   sha=$(gh run view "$run_id" --json headSha --jq .headSha)
   git fetch origin main
   git tag -a "$tag" "$sha" -F /path/to/release-notes.md
   git push origin "refs/tags/$tag"
   gh workflow run release.yml --ref main -f run_id="$run_id" -f tag="$tag"
   ```

Check **Actions → Promote release**, then **Releases**. The workflow requires
the annotated tag to point to the successful CI commit and the milestone to be
closed. It selects the artifact by package version and run attempt, verifies
the checksum, and publishes the unchanged `.tar.gz` and `.tar.gz.sha256`.
If the artifact expired, repeat acceptance with a fresh candidate before
tagging. Do not move a published tag or upload a local replacement.
