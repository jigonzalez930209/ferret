# Flathub

1. Run the **Distribute** workflow for a stable tag: job `flathub-prep` uploads the artifact
   `flathub` (manifest with tag + commit filled in, and `cargo-sources.json`).
2. First submission: fork https://github.com/flathub/flathub, branch from `new-pr`, add those two
   files in a folder named after the app id, open a PR titled `Add io.github.jigonzalez930209.ferret`.
   Reviewers will question `--filesystem=host` (needed: it is a file manager).
3. After acceptance a repo `flathub/io.github.jigonzalez930209.ferret` is created; update it per
   release by re-running the job and committing the two files (flathubbot also opens PRs on tag changes).
