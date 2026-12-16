# ZombieBuddy maintenance

Keep changes small. Avoid fallback paths. Preserve the MIT notice, mod ID, Java namespace, Lua APIs and legacy signatures. Build the agent from this tree. Do not track, install or download upstream ZombieBuddy releases. Keep game files, private keys, Steam credentials and real saves out of Git, Actions and artifacts.

## Verification

- From the root run `python3 -m unittest discover -s tests`, `bash scripts/verify-security-tests.sh` and `bash scripts/ci-java.sh` (JDK 25 and C compiler).
- In `runtime/` run `cargo fmt --all --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked --lib --bins --test scanner_tests --test t1_security`, `cargo build --locked --bins` and `target/debug/szb-launch probe`. Linux needs Bubblewrap. A missing backend or failed check blocks startup and release.
- From the root run `SZB_TEST_MXC=1 bash scripts/ci-java.sh` for the explicit sandboxed JVM test. Use `bash scripts/compat-check.sh` on a trusted licensed machine for the production agent and ZBSpec. See [README](README.md) for the environment.
- On a Mac with a Metal device, run `SZB_TEST_METAL=1 bash scripts/ci-java.sh`. Manual and weekly macOS CI also request this test. Require GPU output as well as the JNI result.
- Follow [Workshop inspection](tests/workshop/README.md) on a disposable runner. Compare the reviewed snapshot and signer IDs. Never grant execution approval based on a signature or an inspection result.
- Follow [packaging and local checks](doc/WORKSHOP.md) to test a portable build. Run the packaged `render-test tests/render` on a licensed machine. On a licensed Mac, also run `python3 tests/selector/check.py "$bin"` with the packaged executable. Check real window visibility, the game selector, a dependency toggle and persistence across restarts. Report any untested end-user step separately. Keep live Workshop publishing separate from checks and CI.
- Record the exact OS, architecture, game build, bundled JVM, GPU and failures in [ROADMAP](ROADMAP.md). Count skipped and aborted cases separately. For Viewpoint require both Java entry points on Apple silicon, a fresh world and visible camera transitions. The loader can continue after a mod error. Check the logs even when the JVM exits successfully. Keep temporary approvals and native files out of the tree.

## Automation

Run the daily monitor locally with `python3 scripts/watch-updates.py`. Advance the checked-in baseline only after independent revalidation. Use [Renovate](https://docs.renovatebot.com/configuration-options/#forkprocessing) for dependency proposals. The app needs access to the fork.

For user-directed local development, inspect each protected diff and run relevant tests. If the changes are intentional and safe, refresh the baseline with `python3 scripts/security-contract-hash.py --write` without asking for separate hash approval. Verify the new manifest. Preserve branch review requirements. Never let a repair job rewrite hashes, approve a PR, bypass checks, publish, or control billing. Only the owner may enable [Codex](https://developers.openai.com/codex/github-action) after a separately enforced spending limit and a protected environment are in place. Keep the default off. Use standard public runners. No paid infrastructure is authorized. See [SECURITY](SECURITY.md).
