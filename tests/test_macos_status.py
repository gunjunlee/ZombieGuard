import unittest

from scripts.macos_status import verified


class MacReportTests(unittest.TestCase):
    sha = "1" * 40
    tree = "2" * 40
    report = {
        "url": f"https://api.github.com/repos/gunjunlee/ZombieGuard/statuses/{sha}",
        "creator": {"id": 21012945},
        "context": "zombieguard/local-macos-v1",
        "description": f"tree:{tree}",
        "state": "success",
    }

    def test_exact_report(self):
        self.assertTrue(verified([{}, self.report], self.sha, self.tree))

    def test_missing_or_untrusted(self):
        self.assertFalse(verified([], self.sha, self.tree))
        for override in ({"creator": None}, {"creator": {"id": 1}}, {"context": "other"},
                         {"state": "pending"}, {"state": "failure"}, {"url": ""}):
            self.assertFalse(verified([dict(self.report, **override)], self.sha, self.tree))

    def test_reject_stale_or_superseded_report(self):
        self.assertFalse(verified([self.report], "3" * 40, self.tree))
        self.assertFalse(verified([self.report], self.sha, "3" * 40))
        for state in ("pending", "error", "failure"):
            self.assertFalse(verified([dict(self.report, state=state), self.report], self.sha, self.tree))
