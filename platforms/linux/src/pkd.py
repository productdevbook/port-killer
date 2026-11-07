"""
Client for pkd, the PortKiller daemon.

pkd speaks newline-delimited JSON-RPC 2.0 on a Unix socket. When it runs,
the app lists ports and kills through it, so the tray, `pk` and pkd's
activity log agree; every call returns None without it and the caller
scans in-process instead.
"""
import json
import os
import shutil
import socket
import subprocess
import threading

TIMEOUT = 3.0


class PkdError(Exception):
    """pkd answered with an error"""


def socket_path(env=None):
    """pkd's socket for this user, by the same rules the daemon uses"""
    env = os.environ if env is None else env
    over = env.get("PORTKILLER_SOCKET")
    if over:
        return over
    state = env.get("XDG_STATE_HOME") or os.path.join(env.get("HOME", "/tmp"), ".local", "state")
    path = os.path.join(state, "portkiller", "pkd.sock")
    # sun_path is short; pkd falls back to /tmp for long home directories
    if len(path) > 100:
        return f"/tmp/portkiller-{env.get('USER', 'default')}/pkd.sock"
    return path


def call(method, params=None, path=None, timeout=TIMEOUT):
    """
    Call a method; None when pkd can't be reached. Once the request is sent,
    an error answer, a timeout or a dropped connection raises PkdError: pkd
    may be acting on it, so callers must not redo the work themselves.
    """
    try:
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.settimeout(TIMEOUT)
        sock.connect(path or socket_path())
    except OSError:
        return None
    sock.settimeout(timeout)
    with sock:
        try:
            request = {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
            sock.sendall((json.dumps(request) + "\n").encode())
            buffer = b""
            while True:
                while b"\n" not in buffer:
                    chunk = sock.recv(65536)
                    if not chunk:
                        raise PkdError("pkd closed the connection")
                    buffer += chunk
                line, buffer = buffer.split(b"\n", 1)
                if not line.strip():
                    continue
                message = json.loads(line)
                # Skip pushed notifications; ours carries id 1
                if message.get("id") != 1:
                    continue
                if "error" in message:
                    raise PkdError(message["error"].get("message", "error"))
                return message.get("result")
        except (OSError, ValueError) as e:
            raise PkdError(f"no answer to {method}: {e}") from e


def list_ports(path=None):
    """Listening TCP ports in the scanner's shape, or None without pkd"""
    try:
        rows = call("ports.list", {"all": True}, path)
    except PkdError:
        return None
    if rows is None:
        return None
    ports, seen = [], set()
    for row in rows:
        pid = row.get("pid")
        if row.get("protocol") != "tcp" or pid is None or (row["port"], pid) in seen:
            continue
        seen.add((row["port"], pid))
        process = row.get("process") or {}
        address = row.get("address", "*")
        ports.append({
            "port": row["port"],
            "pid": pid,
            "process_name": process.get("name", "unknown"),
            "command": process.get("command") or "Unknown",
            # A hosts-file name (kubefwd) says what 127.1.x.y doesn't
            "address": (row.get("hosts") or [None])[0]
            or ("*" if address in ("0.0.0.0", "::") else address),
        })
    return ports


def kill(pid, force=False, path=None):
    """True/False from pkd, None without it"""
    try:
        outcome = call("kill", {
            "target": {"type": "pid", "value": pid},
            "mode": "force" if force else "graceful",
            "tree": True,
            "client": "tray",
        }, path, timeout=15)  # a graceful kill waits up to 2.5 s per process
    except PkdError as e:
        print(f"pkd could not kill {pid}: {e}")
        return False
    if outcome is None:
        return None
    return not outcome.get("failed") and bool(outcome.get("stopped"))


class Subscription:
    """
    A long-lived connection to pkd on a background thread. on_change() runs
    when a port opens, closes or is killed (and after every reconnect),
    on_alert(title, body) when one of pkd's automations notifies; with the
    "routes" topic, a route changing state counts as a change too. Both run
    on that thread; GTK callers hop back with GLib.idle_add.
    """

    def __init__(self, on_change, on_alert, path=None, on_connect=None,
                 topics=("events", "alerts")):
        self.on_change = on_change
        self.topics = list(topics)
        self.on_alert = on_alert
        self.on_connect = on_connect
        self.path = path
        self.connected = False
        self._stopped = threading.Event()
        self._sock = None
        threading.Thread(target=self._run, name="pkd subscription", daemon=True).start()

    def stop(self):
        self._stopped.set()
        sock = self._sock
        if sock is not None:
            try:
                sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    def _run(self):
        delay = 1
        while not self._stopped.is_set():
            if self._session():
                delay = 1
            self.connected = False
            self._stopped.wait(delay)
            delay = min(delay * 2, 10)

    def _session(self):
        try:
            sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            sock.settimeout(TIMEOUT)
            sock.connect(self.path or socket_path())
        except OSError:
            return False
        self._sock = sock
        with sock:
            try:
                request = {"jsonrpc": "2.0", "id": 1, "method": "subscribe",
                           "params": {"topics": self.topics}}
                sock.sendall((json.dumps(request) + "\n").encode())
                # Idle until pkd pushes something
                sock.settimeout(None)
                self.connected = True
                if self.on_connect:
                    self.on_connect()
                self.on_change()
                for line in sock.makefile("r", encoding="utf-8"):
                    if not line.strip():
                        continue
                    message = json.loads(line)
                    method = message.get("method")
                    if method in ("event", "route"):
                        self.on_change()
                    elif method == "alert":
                        params = message.get("params") or {}
                        self.on_alert(params.get("title", "PortKiller"), params.get("body", ""))
                return True
            except (OSError, ValueError):
                return self.connected
            finally:
                self._sock = None


_sync_timer = None
_sync_lock = threading.Lock()


def schedule_sync(delay=0.8):
    """
    Hand the app's settings to pkd soon (a burst of saves makes one run):
    `pk migrate --sync` makes config.toml match config.json.
    """
    global _sync_timer
    pk = bundled_pk()
    if pk is None:
        return
    with _sync_lock:
        if _sync_timer is not None:
            _sync_timer.cancel()
        _sync_timer = threading.Timer(delay, _run_pk, args=(pk, "migrate", "--sync", "--json"))
        _sync_timer.daemon = True
        _sync_timer.start()


def bundled_pk():
    """`pk` shipped next to the app (AppImage, deb), else on PATH"""
    here = os.path.dirname(os.path.abspath(__file__))
    for candidate in (os.path.join(here, "..", "bin", "pk"), shutil.which("pk")):
        if candidate and os.access(candidate, os.X_OK):
            return os.path.normpath(candidate)
    return None


def stable_copy(pk, env=None):
    """
    An AppImage is mounted at a new /tmp path on every run, so a unit
    pointing inside it breaks at the next login: copy pk and pkd to
    ~/.local/share/portkiller/bin first and install from there.
    """
    env = os.environ if env is None else env
    if not (env.get("APPIMAGE") or pk.startswith("/tmp/.mount_")):
        return pk
    data = env.get("XDG_DATA_HOME") or os.path.join(env.get("HOME", "/tmp"), ".local", "share")
    target = os.path.join(data, "portkiller", "bin")
    os.makedirs(target, exist_ok=True)
    for name in ("pk", "pkd"):
        src = os.path.join(os.path.dirname(pk), name)
        dst = os.path.join(target, name)
        # Replace via rename, so a running pkd keeps its old file
        shutil.copy2(src, dst + ".new")
        os.replace(dst + ".new", dst)
    return os.path.join(target, "pk")


def ensure_running():
    """Install pkd as a systemd user unit (and start it) unless one answers"""
    try:
        if call("daemon.status") is not None:
            return
    except PkdError:
        return
    pk = bundled_pk()
    if pk is None:
        return
    try:
        pk = stable_copy(pk)
    except OSError as e:
        print(f"Could not copy pkd out of the AppImage: {e}")
        return
    # In the background: the install waits for pkd to come up
    threading.Thread(target=_run_pk, args=(pk, "daemon", "install"), daemon=True).start()


def _run_pk(pk, *args):
    try:
        done = subprocess.run(
            [pk, *args],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=60,
        )
    except (OSError, subprocess.SubprocessError) as e:
        print(f"pk {' '.join(args)}: {e}")
        return False
    if done.returncode != 0:
        print(f"pk {' '.join(args)} failed: {done.stderr.strip()}")
        return False
    return True
