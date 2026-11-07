"""
Tests for the pkd client against a fake daemon on a temporary socket.

Run with:  python3 -m unittest discover -s platforms/linux/tests
"""
import json
import os
import socket
import sys
import tempfile
import threading
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))

from src import pkd

ROWS = [
    {"port": 3000, "protocol": "tcp", "address": "0.0.0.0", "pid": 42, "connections": 0,
     "process": {"name": "node", "command": "node server.js", "pid": 42}},
    {"port": 3000, "protocol": "tcp", "address": "::", "pid": 42, "connections": 0,
     "process": {"name": "node", "command": "node server.js", "pid": 42}},
    {"port": 5353, "protocol": "udp", "address": "0.0.0.0", "pid": 7, "connections": 0, "process": None},
    {"port": 22, "protocol": "tcp", "address": "127.0.0.1", "pid": None, "connections": 0, "process": None},
]


class FakePkd:
    """Answers each request line; pushes a notification first to test skipping"""

    def __init__(self, answer):
        self.dir = tempfile.mkdtemp(prefix="pkd-")
        self.path = os.path.join(self.dir, "s.sock")
        self.answer = answer
        self.requests = []
        self.server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.server.bind(self.path)
        self.server.listen()
        threading.Thread(target=self.serve, daemon=True).start()

    def serve(self):
        while True:
            try:
                conn, _ = self.server.accept()
            except OSError:
                return
            with conn:
                request = json.loads(conn.makefile().readline())
                self.requests.append(request)
                conn.sendall(b'{"jsonrpc":"2.0","method":"event","params":{}}\n')
                conn.sendall((json.dumps(self.answer(request)) + "\n").encode())

    def close(self):
        self.server.close()
        os.unlink(self.path)
        os.rmdir(self.dir)


class TestSocketPath(unittest.TestCase):
    def test_override(self):
        self.assertEqual(pkd.socket_path({"PORTKILLER_SOCKET": "/tmp/x.sock"}), "/tmp/x.sock")

    def test_state_dir(self):
        self.assertEqual(pkd.socket_path({"HOME": "/home/a"}), "/home/a/.local/state/portkiller/pkd.sock")
        self.assertEqual(pkd.socket_path({"XDG_STATE_HOME": "/s"}), "/s/portkiller/pkd.sock")

    def test_long_home_falls_back_to_tmp(self):
        env = {"HOME": "/home/" + "a" * 100, "USER": "a"}
        self.assertEqual(pkd.socket_path(env), "/tmp/portkiller-a/pkd.sock")


class TestCalls(unittest.TestCase):
    def test_no_daemon(self):
        self.assertIsNone(pkd.list_ports("/tmp/pk-nothing-%d.sock" % os.getpid()))
        self.assertIsNone(pkd.kill(1, path="/tmp/pk-nothing-%d.sock" % os.getpid()))

    def test_list_ports(self):
        fake = FakePkd(lambda r: {"jsonrpc": "2.0", "id": r["id"], "result": ROWS})
        try:
            ports = pkd.list_ports(fake.path)
        finally:
            fake.close()
        self.assertEqual(ports, [{"port": 3000, "pid": 42, "process_name": "node",
                                  "command": "node server.js", "address": "*"}])
        self.assertEqual(fake.requests[0]["params"], {"all": True})

    def test_kill(self):
        fake = FakePkd(lambda r: {"jsonrpc": "2.0", "id": r["id"],
                                  "result": {"stopped": [42], "containers": [], "failed": []}})
        try:
            self.assertTrue(pkd.kill(42, force=True, path=fake.path))
        finally:
            fake.close()
        params = fake.requests[0]["params"]
        self.assertEqual(params["target"], {"type": "pid", "value": 42})
        self.assertEqual(params["mode"], "force")

    def test_error_answer_is_a_failed_kill(self):
        fake = FakePkd(lambda r: {"jsonrpc": "2.0", "id": r["id"],
                                  "error": {"code": -32000, "message": "no such process"}})
        try:
            self.assertFalse(pkd.kill(42, path=fake.path))
        finally:
            fake.close()


class TestStableCopy(unittest.TestCase):
    def test_plain_install_is_used_as_is(self):
        self.assertEqual(pkd.stable_copy("/usr/lib/port-killer/bin/pk", {}), "/usr/lib/port-killer/bin/pk")

    def test_appimage_copies_out(self):
        root = tempfile.mkdtemp(prefix="pkd-")
        mount, home = os.path.join(root, "mount"), os.path.join(root, "home")
        os.makedirs(mount)
        for name in ("pk", "pkd"):
            with open(os.path.join(mount, name), "w") as f:
                f.write(name)
        env = {"APPIMAGE": "/x/PortKiller.AppImage", "HOME": home}
        pk = pkd.stable_copy(os.path.join(mount, "pk"), env)
        self.assertEqual(pk, os.path.join(home, ".local/share/portkiller/bin/pk"))
        with open(os.path.join(os.path.dirname(pk), "pkd")) as f:
            self.assertEqual(f.read(), "pkd")
        # A second run replaces the copies
        self.assertEqual(pkd.stable_copy(os.path.join(mount, "pk"), env), pk)


if __name__ == "__main__":
    unittest.main()
