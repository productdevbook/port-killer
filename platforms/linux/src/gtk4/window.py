"""
The GTK4 / libadwaita window on pkd: Services (by project), Ports, Routes
and Activity, kept current by pkd's pushed events. Every pkd call runs on
a worker thread; results come back to GTK with GLib.idle_add.
"""
import sys
import threading

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gio, GLib, Gtk  # noqa: E402

from .. import pkd  # noqa: E402
from . import model  # noqa: E402

APP_ID = "com.portkiller.Window"


def in_background(work, done):
    """Run work() on a thread, then done(result) on the GTK thread"""
    def run():
        try:
            result = work()
        except pkd.PkdError as e:
            result = e
        GLib.idle_add(lambda: done(result) and False)
    threading.Thread(target=run, daemon=True).start()


def clear(box):
    child = box.get_first_child()
    while child is not None:
        nxt = child.get_next_sibling()
        box.remove(child)
        child = nxt


class Page(Gtk.ScrolledWindow):
    """A scrolling column of preference groups, rebuilt on every load"""

    def __init__(self, empty_title, empty_body, icon):
        super().__init__(vexpand=True)
        self.clamp = Adw.Clamp(maximum_size=860, margin_top=12, margin_bottom=24,
                               margin_start=12, margin_end=12)
        self.column = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=18)
        self.clamp.set_child(self.column)
        self.empty = Adw.StatusPage(title=empty_title, description=empty_body, icon_name=icon)
        self.set_child(self.clamp)

    def show(self, groups):
        clear(self.column)
        if not groups:
            self.set_child(self.empty)
            return
        if self.get_child() is not self.clamp:
            self.set_child(self.clamp)
        for g in groups:
            self.column.append(g)


class Window(Adw.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title="PortKiller", default_width=880, default_height=640)
        self.query = ""
        self.data = {"services": None, "ports": None, "routes": None, "events": None}

        self.toasts = Adw.ToastOverlay()
        view = Adw.ToolbarView()
        self.toasts.set_child(view)
        self.set_content(self.toasts)

        self.stack = Adw.ViewStack()
        self.services = Page("No Services", "Dev servers, databases and containers show up here", "view-grid-symbolic")
        self.ports = Page("No Ports", "Nothing is listening", "network-wired-symbolic")
        self.routes = Page("No Routes", "Share a port with Expose, or forward a cluster service with pk forward", "send-to-symbolic")
        self.activity = Page("No Activity", "Ports opening, closing and being killed show up here", "document-open-recent-symbolic")
        self.stack.add_titled_with_icon(self.services, "services", "Services", "view-grid-symbolic")
        self.stack.add_titled_with_icon(self.ports, "ports", "Ports", "network-wired-symbolic")
        self.stack.add_titled_with_icon(self.routes, "routes", "Routes", "send-to-symbolic")
        self.stack.add_titled_with_icon(self.activity, "activity", "Activity", "document-open-recent-symbolic")

        header = Adw.HeaderBar()
        header.set_title_widget(Adw.ViewSwitcher(stack=self.stack, policy=Adw.ViewSwitcherPolicy.WIDE))
        search = Gtk.SearchEntry(placeholder_text="Filter")
        search.connect("search-changed", self.on_search)
        header.pack_start(search)
        expose = Gtk.Button(icon_name="list-add-symbolic", tooltip_text="Expose a port")
        expose.connect("clicked", lambda _b: self.expose_dialog())
        header.pack_end(expose)
        view.add_top_bar(header)

        self.banner = Adw.Banner(title="PortKiller's daemon is not running", button_label="Start It")
        self.banner.connect("button-clicked", lambda _b: (pkd.ensure_running(), GLib.timeout_add_seconds(3, self.reload_once)))
        view.add_top_bar(self.banner)
        view.set_content(self.stack)

        self.subscription = pkd.Subscription(
            on_change=lambda: GLib.idle_add(self.reload_once),
            on_alert=lambda t, b: GLib.idle_add(lambda: self.toast(f"{t}: {b}") and False),
            topics=("events", "alerts", "routes"),
        )
        self.connect("close-request", lambda _w: self.subscription.stop() and False)
        self.reload()
        # pkd pushes changes; this only catches what doesn't make an event
        GLib.timeout_add_seconds(15, self.reload_once_keep)

    # ---- loading -----------------------------------------------------------

    def reload_once(self):
        self.reload()
        return False

    def reload_once_keep(self):
        self.reload()
        return True

    def reload(self):
        def work():
            return {
                "services": pkd.call("services.list"),
                "ports": pkd.call("ports.list", {"all": True}),
                "routes": pkd.call("routes.list"),
                "events": pkd.call("events.list", {"limit": 200}),
            }

        def done(result):
            if isinstance(result, Exception):
                self.toast(str(result))
                return
            self.data = result
            self.banner.set_revealed(result["services"] is None)
            self.render()
        in_background(work, done)

    def on_search(self, entry):
        self.query = entry.get_text().strip()
        self.render()

    def render(self):
        self.render_services()
        self.render_ports()
        self.render_routes()
        self.render_activity()

    # ---- pages -------------------------------------------------------------

    def render_services(self):
        groups = []
        for project, services in model.service_groups(self.data["services"], self.query):
            group = Adw.PreferencesGroup(
                title=GLib.markup_escape_text(project["name"] if project else "Other"),
                description=GLib.markup_escape_text(model.project_subtitle(project)) if project else None,
            )
            if project and len(services) > 1:
                stop_all = Gtk.Button(label="Stop All", valign=Gtk.Align.CENTER)
                stop_all.add_css_class("flat")
                stop_all.connect("clicked", lambda _b, p=project: self.stop({"type": "project", "value": p["id"]}, p["name"]))
                group.set_header_suffix(stop_all)
            for s in services:
                row = Adw.ActionRow(title=GLib.markup_escape_text(s["name"]),
                                    subtitle=GLib.markup_escape_text(model.service_subtitle(s)))
                if s.get("runtime") and s["runtime"] != "unknown":
                    tag = Gtk.Label(label=s["runtime"], valign=Gtk.Align.CENTER)
                    tag.add_css_class("dim-label")
                    row.add_suffix(tag)
                row.add_suffix(self.stop_button(lambda s=s: self.stop({"type": "service", "value": s["id"]}, s["name"])))
                group.add(row)
            groups.append(group)
        self.services.show(groups)

    def render_ports(self):
        rows = model.port_rows(self.data["ports"], self.query)
        if not rows:
            self.ports.show([])
            return
        group = Adw.PreferencesGroup()
        for r in rows:
            row = Adw.ActionRow(title=GLib.markup_escape_text(r["title"]),
                                subtitle=GLib.markup_escape_text(r["subtitle"]))
            if r["pid"]:
                row.add_suffix(self.stop_button(lambda r=r: self.stop({"type": "pid", "value": r["pid"]}, f":{r['port']}"), label="Kill"))
            group.add(row)
        self.ports.show([group])

    def render_routes(self):
        routes = [r for r in model.sorted_routes(self.data["routes"])
                  if model.matches(self.query, model.route_title(r), r.get("address"))]
        if not routes:
            self.routes.show([])
            return
        group = Adw.PreferencesGroup()
        for r in routes:
            row = Adw.ActionRow(title=GLib.markup_escape_text(model.route_title(r)),
                                subtitle=GLib.markup_escape_text(model.route_subtitle(r)))
            row.set_subtitle_selectable(True)
            if r.get("state") in model.ACTIVE:
                if r.get("address"):
                    copy = Gtk.Button(icon_name="edit-copy-symbolic", valign=Gtk.Align.CENTER, tooltip_text="Copy address")
                    copy.add_css_class("flat")
                    copy.connect("clicked", lambda _b, a=r["address"]: (self.get_clipboard().set(a), self.toast("Copied")))
                    row.add_suffix(copy)
                row.add_suffix(self.stop_button(lambda r=r: self.stop_route(r["id"])))
            group.add(row)
        self.routes.show([group])

    def render_activity(self):
        events = [e for e in (self.data["events"] or [])
                  if model.matches(self.query, e.get("text"), e.get("process"), e.get("kind"))]
        if not events:
            self.activity.show([])
            return
        group = Adw.PreferencesGroup()
        for e in events:
            item = model.event_row(e)
            group.add(Adw.ActionRow(title=GLib.markup_escape_text(item["title"]),
                                    subtitle=GLib.markup_escape_text(item["subtitle"])))
        self.activity.show([group])

    # ---- actions -----------------------------------------------------------

    def stop_button(self, action, label="Stop"):
        button = Gtk.Button(label=label, valign=Gtk.Align.CENTER)
        button.connect("clicked", lambda _b: action())
        return button

    def stop(self, target, what):
        def work():
            return pkd.call("kill", {"target": target, "mode": "graceful", "tree": True, "client": "tray"}, timeout=15)

        def done(outcome):
            if isinstance(outcome, Exception) or outcome is None:
                self.toast(f"Could not stop {what}: {outcome or 'daemon not running'}")
            elif outcome.get("failed"):
                self.toast(f"Could not stop {what}: {outcome['failed'][0].get('error')}")
            else:
                self.toast(f"Stopped {what}")
            self.reload()
        in_background(work, done)

    def stop_route(self, route_id):
        in_background(lambda: pkd.call("routes.stop", {"id": route_id}),
                      lambda r: (self.toast(str(r)) if isinstance(r, Exception) else None, self.reload()))

    def expose_dialog(self):
        dialog = Adw.AlertDialog(heading="Expose a Port", body="Reachable from elsewhere until you stop it, also with this window closed.")
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        port = Adw.EntryRow(title="Local port")
        port.set_input_purpose(Gtk.InputPurpose.DIGITS)
        choices = list(model.PROVIDERS.items())
        via = Adw.ComboRow(title="Through", model=Gtk.StringList.new([title for _v, title in choices]))
        listbox = Gtk.ListBox(selection_mode=Gtk.SelectionMode.NONE)
        listbox.add_css_class("boxed-list")
        listbox.append(port)
        listbox.append(via)
        box.append(listbox)
        dialog.set_extra_child(box)
        dialog.add_response("cancel", "Cancel")
        dialog.add_response("expose", "Expose")
        dialog.set_response_appearance("expose", Adw.ResponseAppearance.SUGGESTED)

        def on_response(_d, response):
            if response != "expose":
                return
            text = port.get_text().strip()
            if not text.isdigit() or not 0 < int(text) < 65536:
                self.toast("A port is a number from 1 to 65535")
                return
            spec = {"via": choices[via.get_selected()][0], "local_port": int(text)}
            in_background(lambda: pkd.call("routes.start", spec),
                          lambda r: (self.toast(f"Could not expose: {r}" if isinstance(r, Exception) else f"Starting :{text}"), self.reload()))
        dialog.connect("response", on_response)
        dialog.present(self)

    def toast(self, text):
        self.toasts.add_toast(Adw.Toast(title=GLib.markup_escape_text(text), timeout=4))


class App(Adw.Application):
    def __init__(self):
        super().__init__(application_id=APP_ID, flags=Gio.ApplicationFlags.DEFAULT_FLAGS)

    def do_activate(self):
        # A second launch (from the tray) brings the open window forward
        window = self.get_active_window() or Window(self)
        window.present()


def main():
    return App().run(sys.argv)
