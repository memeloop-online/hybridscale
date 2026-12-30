# Releasing Hybridscale

CI checks formatting, Clippy and tests on pull requests and pushes to `main`.
Both build the Linux amd64 archive for `x86_64-unknown-linux-musl`, check
for static linking and run the archived binary's `--version` and offline
`hat` command as a non-root user on clean Alpine and Ubuntu images.
Only CI runs triggered by pushes to `main` upload the archive and its SHA-256
file. The release workflow uses GitHub's built-in token to publish those two
files without rebuilding the binary or deploying it to hosts.

## Check a candidate before tagging

For example, the [v1.0.1 release](https://github.com/memeloop-online/hybridscale/releases/tag/v1.0.1)
came from run `52751522608`. To inspect a candidate in a fresh directory,
substitute its run ID and version below. Use the checksum of the archive,
not the extracted executable.

```sh
set -eu
export GH_REPO=memeloop-online/hybridscale
run_id=52751522608
name=hybridscale-v1.0.1-linux-amd64
attempt=$(gh run view "$run_id" --json attempt --jq .attempt)
gh run download "$run_id" --name "$name-$attempt" --dir candidate
(cd candidate && sha256sum -c "$name.tar.gz.sha256")
```

Expect `hybridscale-v1.0.1-linux-amd64.tar.gz: OK`. If the historical
artifact has expired, the published release assets can still be inspected;
they are not input for a new promotion. Stop on a mismatch.
The CI smoke test checks `hybridscale 1.0.1` and the `west` Pod range
`10.32.2.0/24` in Hat output for the synthetic east/west pair. Record
[live acceptance and limits](support.md) separately from CI results.

## Promote a new version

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
