import os
import unittest

from src.gtk4 import model

INVENTORY = {
    "projects": [
        {"id": "p2", "name": "web", "root": os.path.expanduser("~/code/web"), "branch": "main"},
        {"id": "p1", "name": "api", "root": "/srv/api"},
    ],
    "services": [
        {"id": "s3", "name": "vite", "project_id": "p2", "ports": [5173], "runtime": "node"},
        {"id": "s1", "name": "postgres", "project_id": None, "ports": [5432]},
        {"id": "s2", "name": "bun", "project_id": "p1", "ports": [3000], "pid": 42,
         "rss_bytes": 1536 * 1024, "started_at": 1000},
        {"id": "s4", "name": "storybook", "project_id": "p2", "ports": [6006]},
    ],
}


class Gtk4ModelTests(unittest.TestCase):
    def test_human_bytes_and_uptime(self):
        self.assertEqual(model.human_bytes(512), "512 B")
        self.assertEqual(model.human_bytes(1536), "1.5 KB")
        self.assertEqual(model.uptime(1000, now=1000 + 3 * 3600 + 5), "3h")
        self.assertEqual(model.uptime(None), "")

    def test_services_group_by_project_others_last(self):
        groups = model.service_groups(INVENTORY)
        self.assertEqual([p and p["name"] for p, _ in groups], ["api", "web", None])
        self.assertEqual([s["name"] for s in groups[1][1]], ["storybook", "vite"])

    def test_filter_keeps_whole_project_or_matching_services(self):
        self.assertEqual([len(s) for _, s in model.service_groups(INVENTORY, "web")], [2])
        groups = model.service_groups(INVENTORY, "5432")
        self.assertEqual([(p, [s["name"] for s in ss]) for p, ss in groups], [(None, ["postgres"])])

    def test_subtitles(self):
        bun = INVENTORY["services"][2]
        self.assertEqual(model.service_subtitle(bun, now=1000 + 120), ":3000 · 1.5 MB · up 2m · pid 42")
        self.assertEqual(model.project_subtitle(INVENTORY["projects"][0]), "main · ~/code/web")

    def test_port_rows_dedupe_tcp_and_sort(self):
        rows = [
            {"port": 8080, "protocol": "tcp", "pid": None, "address": "0.0.0.0"},
            {"port": 3000, "protocol": "tcp", "pid": 7, "process": {"name": "node"}, "address": "::"},
            {"port": 3000, "protocol": "tcp", "pid": 7, "process": {"name": "node"}, "address": "0.0.0.0"},
            {"port": 53, "protocol": "udp", "pid": 1},
        ]
        out = model.port_rows(rows)
        self.assertEqual([r["port"] for r in out], [3000, 8080])
        self.assertIn("owner unknown", out[1]["subtitle"])
        self.assertEqual(model.port_rows(rows, "node")[0]["title"], ":3000  node")

    def test_routes(self):
        routes = [
            {"id": "r-1", "state": "stopped", "spec": {"via": "ngrok", "local_port": 1}},
            {"id": "r-2", "state": "live", "address": "https://a.trycloudflare.com",
             "spec": {"via": "cloudflare_quick", "local_port": 3000}},
            {"id": "r-3", "state": "failed", "error": "no kubectl",
             "spec": {"via": "kubectl", "local_port": 8080, "resource": "svc/api", "remote_port": 80}},
            {"id": "r-4", "state": "live", "spec": {"via": "custom", "provider": "bore", "local_port": 4000}},
        ]
        ordered = model.sorted_routes(routes)
        self.assertEqual([r["id"] for r in ordered], ["r-4", "r-2", "r-3", "r-1"])
        self.assertEqual(model.route_title(routes[1]), ":3000  Cloudflare quick")
        self.assertEqual(model.route_title(routes[2]), ":8080  kubectl svc/api:80")
        self.assertEqual(model.route_title(routes[3]), ":4000  bore")
        self.assertEqual(model.route_subtitle(routes[2]), "failed · no kubectl")

    def test_event_row(self):
        row = model.event_row({"at": 0, "kind": "killed", "text": ":3000 node killed",
                               "actor": {"type": "user", "name": "tray"}})
        self.assertEqual(row["title"], ":3000 node killed")
        self.assertTrue(row["subtitle"].endswith("killed · via tray"))

    def test_service_columns(self):
        bun = INVENTORY["services"][2]
        self.assertEqual(model.service_ports(bun), ":3000")
        self.assertEqual(model.service_sub({**bun, "runtime": "bun"}), "bun · 1.5 MB · pid 42")
        self.assertEqual(model.service_sub({"runtime": "unknown"}), "")
        self.assertEqual(model.project_meta(INVENTORY["projects"][1], 1), "/srv/api · 1 service")
        self.assertEqual(model.project_meta({"name": "x"}, 3), "3 services")

    def test_port_rows_flag_system_rows(self):
        rows = model.port_rows([
            {"port": 22, "protocol": "tcp", "pid": 1, "process": {"name": "sshd", "user": "root"}},
            {"port": 3000, "protocol": "tcp", "pid": 7, "process": {"name": "node", "user": "me"}},
            {"port": 8080, "protocol": "tcp"},
        ])
        self.assertEqual([(r["port"], r["system"]) for r in rows], [(22, True), (3000, False), (8080, True)])

    def test_route_chips(self):
        quick = {"id": "r-1", "state": "live", "address": "https://a.trycloudflare.com/",
                 "spec": {"via": "cloudflare_quick", "local_port": 3000}}
        tail = {"id": "r-2", "state": "starting", "spec": {"via": "tailscale_serve", "local_port": 3000}}
        dead = {"id": "r-3", "state": "stopped", "spec": {"via": "ngrok", "local_port": 3000}}
        k8s = {"id": "r-4", "state": "failed", "error": "no kubectl",
               "spec": {"via": "kubectl", "local_port": 8080, "resource": "svc/api", "remote_port": 80}}
        self.assertEqual([model.route_kind(r) for r in (quick, tail, k8s)], ["public", "tailnet", "cluster"])
        self.assertEqual(model.route_kind({"spec": {"via": "custom"}}), "public")
        self.assertEqual(model.route_kind({"spec": {}}), "local")
        by_port = model.routes_by_port([quick, tail, dead, k8s])
        self.assertEqual(by_port, {3000: [("tailnet", "Tailscale serve"), ("public", "a.trycloudflare.com")]})
        parts = model.route_parts(quick)
        self.assertEqual((parts["from"], parts["to"], parts["dot"], parts["state"]),
                         ("localhost:3000", "a.trycloudflare.com", "up", "live"))
        failed = model.route_parts(k8s)
        self.assertEqual((failed["dot"], failed["state"]), ("down", "failed · no kubectl"))

    def test_event_badges(self):
        self.assertEqual(model.event_badge("opened"), ("OPEN", "open"))
        self.assertEqual(model.event_badge("closed"), ("CLOSE", ""))
        self.assertEqual(model.event_badge("weird"), ("WEIRD", ""))
        row = model.event_row({"at": 0, "kind": "rule", "text": "x", "actor": {"type": "automation", "name": "r1"}})
        self.assertEqual((row["badge"], row["badge_class"], row["who"]), ("RULE", "rule", "rule r1"))


if __name__ == "__main__":
    unittest.main()
