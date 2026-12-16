# Security contract

The manifest covers launch, enforcement, inspection and regression checks. Run `bash scripts/verify-security-tests.sh` to detect drift. A maintainer or their local coding assistant can regenerate it without a separate hash approval for deliberate, tested changes with `python3 scripts/security-contract-hash.py --write` after inspecting the diff.

A hash list in the same repository cannot enforce a review boundary. Protect the default branch and require independent review of these files, workflows, CODEOWNERS and the manifest before giving automation any write privileges.
