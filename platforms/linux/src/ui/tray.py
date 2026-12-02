import functools
import os
import subprocess
import sys
import threading
import gi
gi.require_version('Gtk', '3.0')
from gi.repository import Gtk, GLib

# Import AppIndicator/AyatanaAppIndicator
try:
    gi.require_version('AppIndicator3', '0.1')
    from gi.repository import AppIndicator3 as appindicator
except (ValueError, ImportError):
    try:
        gi.require_version('AyatanaAppIndicator3', '0.1')
        from gi.repository import AyatanaAppIndicator3 as appindicator
    except (ValueError, ImportError):
        print("Error: AppIndicator3 or AyatanaAppIndicator3 is required.")
        sys.exit(1)

from .dialogs import PortDetailsDialog
from .window import MenuBarWindow
from ..scanner import PortScanner
from ..tray_model import menu_sections
from ..services.cloudflare import cloudflare_service
from ..services.k8s import k8s_service
from ..services.clipboard import copy_to_clipboard, notify
from .. import pkd


@functools.cache
def gtk4_window_available():
    """GTK4 and libadwaita can be loaded (in another process: not this one's GTK3)"""
    probe = "import gi; gi.require_version('Gtk', '4.0'); gi.require_version('Adw', '1'); from gi.repository import Adw"
    try:
        return subprocess.run([sys.executable, "-c", probe], capture_output=True, timeout=10).returncode == 0
    except (OSError, subprocess.SubprocessError):
        return False

APPINDICATOR_ID = 'portkiller'

class PortKillerTrayApp:
    def __init__(self):
        # Locate AppIcon.svg
        from ..config import get_icon_path
        icon_path = get_icon_path()
        if not icon_path:
            icon_path = "utilities-system-monitor"  # Fallback system icon

        self.indicator = appindicator.Indicator.new(
            APPINDICATOR_ID,
            icon_path,
            appindicator.IndicatorCategory.SYSTEM_SERVICES
        )
        self.indicator.set_status(appindicator.IndicatorStatus.ACTIVE)

        self.menu = Gtk.Menu()
        self.indicator.set_menu(self.menu)

        # Cache variables to detect changes and prevent menu flickering/autoclose
        self.last_state = None

        # Searchable browser window, created on first use
        self.window = None

        # Build initial tray menu
        self.refresh_and_build()

        # Set up auto-refresh timer (every 5 seconds)
        GLib.timeout_add_seconds(5, self.auto_refresh)

        # pkd's activity feed: refresh at once on a change, and show its
        # automations' alerts
        from .. import pkd
        self.daemon_feed = pkd.Subscription(
            on_change=lambda: GLib.idle_add(self._refresh_once),
            # Hand favorites over on every (re)connect
            on_connect=pkd.schedule_sync,
            # notify() returns True on success, which would make idle_add repeat it
            on_alert=lambda title, body: GLib.idle_add(lambda: notify(title, body) and False),
        )

    def _refresh_once(self):
        self.auto_refresh()
        # One-shot: don't let GLib repeat it
        return False

    @staticmethod
    def _collect_state():
        """
        Run the system scans. Spawns several subprocesses, so this must never
        run on the GTK main thread.
        """
        ports = PortScanner.scan_ports()
        k8s_forwards = k8s_service.scan_active_forwards()

        # Get cloudflare tunnels
        cf_tunnels = list(cloudflare_service.active_tunnels.values())
        external_cf = cloudflare_service.scan_running_tunnels_from_ps()
        for ext in external_cf:
            if not any(
                (t.port if hasattr(t, 'port') else t.get('port', 0)) == ext['port']
                for t in cf_tunnels
            ):
                cf_tunnels.append(ext)

        # pkd's services by project for the menu's grouped list; without
        # pkd the menu keeps the scanner's flat list below
        try:
            inventory = pkd.call("services.list")
        except pkd.PkdError:
            inventory = None

        return ports, k8s_forwards, cf_tunnels, inventory

    def refresh_and_build(self):
        # Scan off the main thread, then rebuild the menu back on it.
        def worker():
            try:
                ports, k8s_forwards, cf_tunnels, inventory = self._collect_state()
            except Exception as e:
                print(f"Error refreshing port data: {e}")
                return

            def apply():
                self.build_menu_with_data(ports, k8s_forwards, cf_tunnels, inventory)
                return False

            GLib.idle_add(apply)

        threading.Thread(target=worker, daemon=True).start()

    def build_menu_with_data(self, ports, k8s_forwards, cf_tunnels, inventory=None):
        # Clear previous items
        for child in self.menu.get_children():
            self.menu.remove(child)

        # 0. pkd's services by project: a section header per project, then
        # "name  :port" rows (a menu can't show the popover's cards)
        sections, hidden = menu_sections(inventory)
        for section in sections:
            self.menu.append(self._section_header(section["title"]))
            for row in section["rows"]:
                self.menu.append(self._service_item(row))
        if hidden:
            more = Gtk.MenuItem(label=f"{hidden} more in PortKiller…")
            more.connect("activate", lambda w: self.open_main_window())
            self.menu.append(more)
        if sections:
            self.menu.append(Gtk.SeparatorMenuItem())

        # 1. Cloudflare Tunnels Submenu
        cf_label = f"☁️ Cloudflare Tunnels ({len(cf_tunnels)})"
        cf_item = Gtk.MenuItem(label=cf_label)
        cf_submenu = Gtk.Menu()
        cf_item.set_submenu(cf_submenu)
        
        if not cf_tunnels:
            no_cf = Gtk.MenuItem(label="No active tunnels")
            no_cf.set_sensitive(False)
            cf_submenu.append(no_cf)
        else:
            for t in cf_tunnels:
                port_val = t.port if hasattr(t, 'port') else t.get('port', 0)
                url_val = t.url if hasattr(t, 'url') else t.get('url', '')
                t_label = f"Port {port_val} → {url_val if url_val else 'Starting...'}"
                
                # Single tunnel options submenu
                single_t_item = Gtk.MenuItem(label=t_label)
                single_t_submenu = Gtk.Menu()
                single_t_item.set_submenu(single_t_submenu)
                
                if url_val:
                    copy_url_item = Gtk.MenuItem(label="📋 Copy Tunnel URL")
                    copy_url_item.connect("activate", lambda w, u=url_val: self.copy_and_notify(u, "Tunnel URL copied to clipboard!"))
                    single_t_submenu.append(copy_url_item)
                
                stop_tunnel_item = Gtk.MenuItem(label="💀 Stop Tunnel")
                stop_tunnel_item.connect("activate", lambda w, p=port_val: self.stop_cf_tunnel_and_notify(p))
                single_t_submenu.append(stop_tunnel_item)
                
                cf_submenu.append(single_t_item)
        self.menu.append(cf_item)

        # 2. K8s Port Forwards Submenu
        k8s_label = f"☸️ K8s Port Forward ({len(k8s_forwards)})"
        k8s_item = Gtk.MenuItem(label=k8s_label)
        k8s_submenu = Gtk.Menu()
        k8s_item.set_submenu(k8s_submenu)
        
        if not k8s_forwards:
            no_k8s = Gtk.MenuItem(label="No active port forwards")
            no_k8s.set_sensitive(False)
            k8s_submenu.append(no_k8s)
        else:
            for k in k8s_forwards:
                k_label = f"{k.resource} → {k.local_port}:{k.remote_port} ({k.namespace})"
                
                # Single k8s options submenu
                single_k_item = Gtk.MenuItem(label=k_label)
                single_k_submenu = Gtk.Menu()
                single_k_item.set_submenu(single_k_submenu)
                
                copy_port_item = Gtk.MenuItem(label="📋 Copy Local Port")
                copy_port_item.connect("activate", lambda w, p=k.local_port: self.copy_and_notify(str(p), f"Port {p} copied to clipboard!"))
                single_k_submenu.append(copy_port_item)
                
                stop_forward_item = Gtk.MenuItem(label="💀 Stop Port Forward")
                stop_forward_item.connect("activate", lambda w, p=k.pid, r=k.resource: self.stop_k8s_forward_and_notify(p, r))
                single_k_submenu.append(stop_forward_item)
                
                k8s_submenu.append(single_k_item)
        self.menu.append(k8s_item)

        # 3. Local Ports Submenu (Restored direct clicks to open management Dialog)
        local_label = f"🌐 Local Ports ({len(ports)})"
        local_item = Gtk.MenuItem(label=local_label)
        local_submenu = Gtk.Menu()
        local_item.set_submenu(local_submenu)
        
        if not ports:
            no_ports = Gtk.MenuItem(label="No open ports")
            no_ports.set_sensitive(False)
            local_submenu.append(no_ports)
        else:
            for p in ports:
                port_label = f"{p['port']} → {p['process_name']}"
                if p['pid'] != 0:
                    port_label += f" (PID {p['pid']})"
                
                # Port item clicking opens the Dialog modal
                port_item = Gtk.MenuItem(label=port_label)
                port_item.connect("activate", lambda w, port_info=p: self.open_port_dialog(port_info))
                local_submenu.append(port_item)
        self.menu.append(local_item)

        self.menu.append(Gtk.SeparatorMenuItem())

        # Item 4: Open the searchable port browser window
        window_item = Gtk.MenuItem(label="Open PortKiller")
        window_item.connect("activate", lambda w: self.open_main_window())
        self.menu.append(window_item)

        expose_item = Gtk.MenuItem(label="Expose…")
        expose_item.connect("activate", lambda w: self.open_main_window(expose=True))
        self.menu.append(expose_item)

        # Item 5: Refresh Data
        refresh_item = Gtk.MenuItem(label="Refresh Now")
        refresh_item.connect("activate", lambda w: self.refresh_and_build())
        self.menu.append(refresh_item)

        # Item 6: Quit
        quit_item = Gtk.MenuItem(label="Quit PortKiller")
        quit_item.connect("activate", lambda w: self.quit())
        self.menu.append(quit_item)

        self.menu.show_all()

    @staticmethod
    def _section_header(title):
        item = Gtk.MenuItem()
        text = Gtk.Label(xalign=0, use_markup=True)
        text.set_markup(f"<b>{GLib.markup_escape_text(title)}</b>")
        item.add(text)
        item.set_sensitive(False)
        return item

    def _service_item(self, row):
        item = Gtk.MenuItem()
        box = Gtk.Box(spacing=10)
        dot = Gtk.Label(use_markup=True)
        dot.set_markup('<span foreground="#33D17A">●</span>')
        name = Gtk.Label(label=row["name"], xalign=0, hexpand=True)
        port = Gtk.Label(use_markup=True)
        port.set_markup(f"<tt><b>{GLib.markup_escape_text(row['port'])}</b></tt>")
        for w in (dot, name, port):
            box.add(w)
        item.add(box)
        submenu = Gtk.Menu()
        stop = Gtk.MenuItem(label="Stop")
        stop.connect("activate", lambda w, r=row: self.stop_service(r["id"], r["name"]))
        submenu.append(stop)
        item.set_submenu(submenu)
        return item

    def stop_service(self, service_id, name):
        def run():
            try:
                outcome = pkd.call("kill", {"target": {"type": "service", "value": service_id},
                                            "mode": "graceful", "tree": True, "client": "tray"}, timeout=15)
                message = f"Could not stop {name}" if outcome is None or outcome.get("failed") else f"Stopped {name}"
            except pkd.PkdError as e:
                message = f"Could not stop {name}: {e}"

            def done():
                notify("PortKiller", message)
                self.refresh_and_build()
                return False
            GLib.idle_add(done)
        threading.Thread(target=run, daemon=True).start()

    def open_main_window(self, expose=False):
        # The GTK4 window (Services, Ports, Routes, Activity from pkd) runs
        # as its own process; a second launch just raises it. Without GTK4,
        # libadwaita or pkd, the GTK3 browser below is the fallback.
        try:
            daemon_up = pkd.call("daemon.status") is not None
        except pkd.PkdError:
            daemon_up = False
        if daemon_up and gtk4_window_available():
            root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
            subprocess.Popen([sys.executable, "-m", "src.gtk4"] + (["--expose"] if expose else []),
                             cwd=root, start_new_session=True)
            return
        # Created lazily and reused so window state (search, expanded rows)
        # survives between openings.
        if self.window is None:
            self.window = MenuBarWindow()
        self.window.show_near_pointer()

    def quit(self):
        # Tear down any tunnels we own so cloudflared children are not orphaned
        cloudflare_service.stop_all()
        Gtk.main_quit()

    def open_port_dialog(self, p):
        # Open port details dialog
        dialog = PortDetailsDialog(None, p)
        response = dialog.run()
        
        if response == 1:  # Kill Process (SIGTERM)
            if PortScanner.kill_process(p['pid'], force=False):
                notify("Process Terminated", f"Process on port {p['port']} terminated (SIGTERM).")
            else:
                notify("Kill Failed", f"Could not terminate PID {p['pid']} on port {p['port']}.")
        elif response == 2:  # Force Kill (SIGKILL)
            if PortScanner.kill_process(p['pid'], force=True):
                notify("Process Killed", f"Process on port {p['port']} force killed (SIGKILL).")
            else:
                notify("Kill Failed", f"Could not kill PID {p['pid']} on port {p['port']}.")
        elif response == 3:  # Copy PID
            self.copy_and_notify(str(p['pid']), f"PID {p['pid']} copied to clipboard!")
        elif response == 4:  # Copy Port
            self.copy_and_notify(str(p['port']), f"Port {p['port']} copied to clipboard!")
            
        dialog.destroy()
        # Refresh lists soon after closing/killing
        GLib.timeout_add(200, self.refresh_and_build)

    def copy_and_notify(self, text, message):
        copy_to_clipboard(text)
        notify("Action Done", message)

    def stop_cf_tunnel_and_notify(self, port):
        cloudflare_service.stop_tunnel(port)
        notify("Tunnel Stopped", f"Cloudflare Tunnel on port {port} stopped!")
        GLib.timeout_add(200, self.refresh_and_build)

    def stop_k8s_forward_and_notify(self, pid, resource):
        if k8s_service.stop_port_forward(pid):
            notify("Port Forward Stopped", f"Kubernetes port-forward for {resource} stopped!")
        else:
            notify("Port Forward Failed", f"Could not stop port-forward for {resource} (PID {pid}).")
        GLib.timeout_add(200, self.refresh_and_build)

    def auto_refresh(self):
        # Scan off the main thread so the tray stays responsive.
        def worker():
            try:
                ports, k8s_forwards, cf_tunnels, inventory = self._collect_state()
            except Exception as e:
                print(f"Error during auto-refresh: {e}")
                return

            # Hash/Represent current state to compare with previous state
            current_state = {
                'ports': [(p['port'], p['pid'], p['process_name']) for p in ports],
                'k8s': [(k.pid, k.local_port, k.remote_port, k.resource) for k in k8s_forwards],
                'cf': [(t.port if hasattr(t, 'port') else t.get('port', 0),
                        t.url if hasattr(t, 'url') else t.get('url', '')) for t in cf_tunnels],
                'services': [(s['id'], s['name'], tuple(s.get('ports', [])), s.get('project_id'))
                             for s in (inventory or {}).get('services', [])],
            }

            def apply():
                # Rebuild only if something changed (prevents the menu from
                # closing while the user is reading it)
                if self.last_state != current_state:
                    self.last_state = current_state
                    self.build_menu_with_data(ports, k8s_forwards, cf_tunnels, inventory)
                return False

            GLib.idle_add(apply)

        threading.Thread(target=worker, daemon=True).start()
        return True
