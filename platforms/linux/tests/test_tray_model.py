import unittest

from src import tray_model

INVENTORY = {
    "projects": [{"id": "p1", "name": "web"}, {"id": "p0", "name": "api"}],
    "services": [
        {"id": "s1", "name": "vite", "project_id": "p1", "ports": [5173]},
        {"id": "s2", "name": "bun", "project_id": "p0", "ports": [3000, 3001]},
        {"id": "s3", "name": "nginx", "project_id": None, "ports": [80]},
        {"id": "s4", "name": "storybook", "project_id": "p1", "ports": [6006]},
    ],
}


class TrayModelTests(unittest.TestCase):
    def test_sections_by_project_then_other(self):
        sections, hidden = tray_model.menu_sections(INVENTORY)
        self.assertEqual(hidden, 0)
        self.assertEqual([s["title"] for s in sections], ["api", "web", "Other"])
        self.assertEqual(sections[0]["rows"], [{"id": "s2", "name": "bun", "port": ":3000 :3001"}])
        self.assertEqual([r["name"] for r in sections[1]["rows"]], ["storybook", "vite"])

    def test_limit_counts_hidden_and_drops_empty_sections(self):
        sections, hidden = tray_model.menu_sections(INVENTORY, limit=2)
        self.assertEqual(hidden, 2)
        self.assertEqual([s["title"] for s in sections], ["api", "web"])
        self.assertEqual(sum(len(s["rows"]) for s in sections), 2)

    def test_no_inventory(self):
        self.assertEqual(tray_model.menu_sections(None), ([], 0))
        self.assertEqual(tray_model.menu_sections({}), ([], 0))


if __name__ == "__main__":
    unittest.main()
