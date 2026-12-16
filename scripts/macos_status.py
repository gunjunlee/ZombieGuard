"""Check the latest local Mac report for this PR head against the actual merge tree."""
import json
import os
import subprocess
import sys


def verified(statuses, sha, tree):
    # The statuses endpoint returns newest first. Never accept a superseded result.
    for report in statuses:
        if report.get("context") == "zombieguard/local-macos-v1":
            return (
                report.get("state") == "success"
                and (report.get("creator") or {}).get("id") == 21012945
                and report.get("url") == f"https://api.github.com/repos/gunjunlee/ZombieGuard/statuses/{sha}"
                and report.get("description") == f"tree:{tree}"
            )
    return False


if __name__ == "__main__":
    sha = os.environ["PR_HEAD"]
    tree = subprocess.check_output(["git", "rev-parse", "HEAD^{tree}"], text=True).strip()
    result = subprocess.run(
        ["gh", "api", f"repos/gunjunlee/ZombieGuard/commits/{sha}/statuses?per_page=100"],
        stdout=subprocess.PIPE, text=True,
    )
    passed = result.returncode == 0 and verified(json.loads(result.stdout), sha, tree)
    print("Local macOS verification:", passed)
    with open(os.environ["GITHUB_OUTPUT"], "a") as output:
        print("verified=" + str(passed).lower(), file=output)
