"""
The GTK4 / libadwaita window on pkd: Services (by project), Ports, Routes
and Activity, kept current by pkd's pushed events. Every pkd call runs on
a worker thread; results come back to GTK with GLib.idle_add.
"""
import json
import subprocess
import sys
import threading

import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Adw", "1")
from gi.repository import Adw, Gdk, Gio, GLib, Gtk  # noqa: E402

from .. import pkd  # noqa: E402
from . import model, theme  # noqa: E402

APP_ID = "com.portkiller.Window"

NAV = (
    ("services", "Services"),
    ("ports", "Ports"),
    ("routes", "Routes"),
    ("activity", "Activity"),
)


def label(text, *classes, xalign=0.0, **kw):
    """A plain label with css classes (no markup: text is shown as is)"""
    widget = Gtk.Label(label=text, xalign=xalign, **kw)
    for c in classes:
        widget.add_css_class(c)
    return widget


def dot(state):
    """Status dot: 'up', 'warn', 'down' or 'stopped'; always next to a word or the row's text"""
    widget = Gtk.Box(valign=Gtk.Align.CENTER, halign=Gtk.Align.CENTER)
    widget.add_css_class("pk-dot")
    widget.add_css_class(state)
    return widget


def chip(text, kind="local", large=False):
    widget = label(text, "pk-chip", kind, xalign=0.5, valign=Gtk.Align.CENTER, ellipsize=3)
    if large:
        widget.add_css_class("lg")
    return widget


def hbox(spacing=12, *children, **kw):
    box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=spacing, **kw)
    for c in children:
        box.append(c)
    return box


def card():
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, overflow=Gtk.Overflow.HIDDEN, hexpand=True)
    box.add_css_class("pk-card")
    return box


def row_box(first, *children):
    box = hbox(12, *children)
    box.add_css_class("pk-row")
    if first:
        box.add_css_class("first")
    return box


def spacer():
    return Gtk.Box(hexpand=True)


def load_theme(window):
    """One stylesheet for both color schemes: rebuilt when libadwaita's scheme flips"""
    provider = Gtk.CssProvider()
    manager = Adw.StyleManager.get_default()

    def apply(*_args):
        css = theme.build_css(manager.get_dark())
        try:
            provider.load_from_string(css)
        except AttributeError:  # GTK before 4.12
            provider.load_from_data(css.encode())
    apply()
    manager.connect("notify::dark", apply)
    Gtk.StyleContext.add_provider_for_display(
        Gdk.Display.get_default(), provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
    window.add_css_class("pk-window")


def in_background(work, done):
    """Run work() on a thread, then done(result) on the GTK thread"""
    def run():
        try:
            result = work()
        except (pkd.PkdError, OSError, subprocess.SubprocessError) as e:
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
        self.clamp = Adw.Clamp(maximum_size=980, tightening_threshold=980, margin_top=4, margin_bottom=24,
                               margin_start=22, margin_end=22)
        self.column = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=16)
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

        load_theme(self)
        self.toasts = Adw.ToastOverlay()
        self.set_content(self.toasts)
        split = Adw.NavigationSplitView(min_sidebar_width=200, max_sidebar_width=240, sidebar_width_fraction=0.24)
        self.toasts.set_child(split)

        self.stack = Adw.ViewStack()
        self.services = Page("No Services", "Dev servers, databases and containers show up here", "view-grid-symbolic")
        self.ports = Page("No Ports", "Nothing is listening", "network-wired-symbolic")
        self.routes = Page("No Routes", "Share a port with Expose, or forward a cluster service with pk forward", "send-to-symbolic")
        self.activity = Page("No Activity", "Ports opening, closing and being killed show up here", "document-open-recent-symbolic")
        self.stack.add_titled_with_icon(self.services, "services", "Services", "view-grid-symbolic")
        self.stack.add_titled_with_icon(self.ports, "ports", "Ports", "network-wired-symbolic")
        self.stack.add_titled_with_icon(self.routes, "routes", "Routes", "send-to-symbolic")
        self.stack.add_titled_with_icon(self.activity, "activity", "Activity", "document-open-recent-symbolic")

        # Sidebar: the four pages with their counts
        side = Adw.ToolbarView()
        side_header = Adw.HeaderBar()
        side_header.set_title_widget(label("PortKiller", "pk-brand"))
        side.add_top_bar(side_header)
        self.nav = Gtk.ListBox(selection_mode=Gtk.SelectionMode.SINGLE)
        self.nav.add_css_class("pk-nav")
        self.counts = {}
        for name, title in NAV:
            count = label("", "pk-count", xalign=1.0)
            self.counts[name] = count
            item = Gtk.ListBoxRow(name=name)
            item.set_child(hbox(8, label(title, hexpand=True), count))
            self.nav.append(item)
        self.nav.connect("row-selected", self.on_nav)
        side.set_content(self.nav)
        side_page = Adw.NavigationPage(child=side, title="PortKiller")
        side_page.add_css_class("pk-sidebar")
        split.set_sidebar(side_page)

        # Content: title, search and the one strong action, then the page
        view = Adw.ToolbarView()
        header = Adw.HeaderBar()
        header.set_title_widget(Gtk.Box())
        header.set_show_title(False)
        menu = Gio.Menu()
        menu.append("Privileged Helper…", "win.helper")
        header.pack_end(Gtk.MenuButton(icon_name="open-menu-symbolic", menu_model=menu, tooltip_text="Menu"))
        helper = Gio.SimpleAction.new("helper", None)
        helper.connect("activate", lambda *_: self.helper_dialog())
        self.add_action(helper)
        view.add_top_bar(header)

        self.banner = Adw.Banner(title="PortKiller's daemon is not running", button_label="Start It")
        self.banner.connect("button-clicked", lambda _b: (pkd.ensure_running(), GLib.timeout_add_seconds(3, self.reload_once)))
        view.add_top_bar(self.banner)

        self.title = label("Services", "pk-title", hexpand=True)
        search = Gtk.SearchEntry(placeholder_text="Search", width_chars=26, valign=Gtk.Align.CENTER)
        search.add_css_class("pk-search")
        search.connect("search-changed", self.on_search)
        expose = Gtk.Button(label="Expose…", tooltip_text="Share a local port")
        expose.add_css_class("pk-strong")
        expose.connect("clicked", lambda _b: self.expose_dialog())
        top = hbox(10, self.title, search, expose, margin_start=22, margin_end=22, margin_top=2, margin_bottom=12)
        body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        body.append(top)
        body.append(self.stack)
        view.set_content(body)
        split.set_content(Adw.NavigationPage(child=view, title="PortKiller"))
        self.nav.select_row(self.nav.get_row_at_index(0))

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

    def on_nav(self, _listbox, row):
        if row is None:
            return
        name = row.get_name()
        self.stack.set_visible_child_name(name)
        self.title.set_label(dict(NAV)[name])

    def render(self):
        self.render_services()
        self.render_ports()
        self.render_routes()
        self.render_activity()

    def set_count(self, name, n):
        self.counts[name].set_label(str(n) if n else "")

    # ---- pages -------------------------------------------------------------

    def render_services(self):
        cards = []
        inventory = self.data["services"] or {}
        self.set_count("services", len(inventory.get("services", [])))
        chips_by_port = model.routes_by_port(self.data["routes"])
        for project, services in model.service_groups(self.data["services"], self.query):
            box = card()
            head = hbox(10, label(project["name"] if project else "Other", "pk-card-title"),
                        label(model.project_meta(project or {}, len(services)), "pk-card-meta",
                              ellipsize=3, valign=Gtk.Align.BASELINE_FILL),
                        spacer())
            head.add_css_class("pk-card-head")
            if project:
                stop_all = self.stop_button(
                    lambda p=project: self.stop({"type": "project", "value": p["id"]}, p["name"]),
                    tooltip="Stop everything in this project")
                head.append(stop_all)
            box.append(head)
            for i, s in enumerate(services):
                text = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, width_request=210, valign=Gtk.Align.CENTER)
                text.append(label(s["name"], "pk-row-title", ellipsize=3, max_width_chars=26))
                sub = model.service_sub(s)
                if sub:
                    text.append(label(sub, "pk-row-sub", ellipsize=3, max_width_chars=26))
                chips = hbox(4, hexpand=True, valign=Gtk.Align.CENTER)
                for port in s.get("ports", []):
                    for kind, text_ in chips_by_port.get(port, []):
                        chips.append(chip(text_, kind))
                row = row_box(i == 0, dot("up"), text,
                              label(model.service_ports(s), "pk-port", width_chars=7, valign=Gtk.Align.CENTER),
                              chips,
                              label(model.uptime(s.get("started_at")), "pk-uptime", xalign=1.0, width_chars=5,
                                    valign=Gtk.Align.CENTER),
                              self.stop_button(lambda s=s: self.stop({"type": "service", "value": s["id"]}, s["name"]),
                                               secondary=True))
                box.append(row)
            cards.append(box)
        self.services.show(cards)

    def render_ports(self):
        rows = model.port_rows(self.data["ports"], self.query)
        self.set_count("ports", len(rows))
        if not rows:
            self.ports.show([])
            return
        box = card()
        grid = Gtk.Grid()
        for col, title in enumerate(("PORT", "PROCESS", "PID", "USER", "ADDRESS", "")):
            head = label(title, "pk-th", *(["first"] if col == 0 else []), hexpand=col == 4)
            grid.attach(head, col, 0, 1, 1)
        for i, r in enumerate(rows, start=1):
            dim = ["dim"] if r["system"] else []
            cells = [
                hbox(8, dot("stopped" if r["system"] else "up"), label(f":{r['port']}", "pk-port", *dim)),
                label(r["process"], "pk-td", *dim, ellipsize=3, max_width_chars=28),
                label(str(r["pid"] or "—"), "pk-td", "mono", *dim),
                label(r["user"] or "—", "pk-td", *dim),
                label(r["address"] or "—", "pk-td", "mono", *dim),
                self.stop_button(lambda r=r: self.stop({"type": "pid", "value": r["pid"]}, f":{r['port']}"), label="Kill")
                if r["pid"] else Gtk.Box(),
            ]
            for col, cell in enumerate(cells):
                cell.set_margin_top(7)
                cell.set_margin_bottom(7)
                cell.set_valign(Gtk.Align.CENTER)
                cell.set_halign(Gtk.Align.START if col < 5 else Gtk.Align.END)
                cell.set_margin_start(16 if col == 0 else 8)
                cell.set_margin_end(16 if col == 5 else 8)
                grid.attach(cell, col, i, 1, 1)
        grid.set_hexpand(True)
        box.append(grid)
        self.ports.show([box])

    def render_routes(self):
        routes = [r for r in model.sorted_routes(self.data["routes"])
                  if model.matches(self.query, model.route_title(r), r.get("address"))]
        self.set_count("routes", sum(1 for r in (self.data["routes"] or []) if r.get("state") in model.ACTIVE))
        if not routes:
            self.routes.show([])
            return
        box = card()
        for i, r in enumerate(routes):
            parts = model.route_parts(r)
            trail = [chip(parts["from"], large=True), label("→", "pk-muted"),
                     chip(parts["via"], parts["kind"], large=True)]
            if parts["to"]:
                trail += [label("→", "pk-muted"), chip(parts["to"], parts["kind"], large=True)]
            row = row_box(i == 0, dot(parts["dot"]), hbox(8, *trail, hexpand=True),
                          label(parts["state"], "pk-state", parts["dot"], ellipsize=3, max_width_chars=30))
            if r.get("state") in model.ACTIVE:
                if r.get("address"):
                    copy = Gtk.Button(icon_name="edit-copy-symbolic", valign=Gtk.Align.CENTER, tooltip_text="Copy address")
                    copy.add_css_class("pk-icon")
                    copy.connect("clicked", lambda _b, a=r["address"]: (self.get_clipboard().set(a), self.toast("Copied")))
                    row.append(copy)
                row.append(self.stop_button(lambda r=r: self.stop_route(r["id"]), secondary=True))
            box.append(row)
        self.routes.show([box])

    def render_activity(self):
        self.set_count("activity", len(self.data["events"] or []))
        events = [e for e in (self.data["events"] or [])
                  if model.matches(self.query, e.get("text"), e.get("process"), e.get("kind"))]
        if not events:
            self.activity.show([])
            return
        box = card()
        for i, e in enumerate(events):
            item = model.event_row(e)
            badge = label(item["badge"], "pk-badge", *([item["badge_class"]] if item["badge_class"] else []),
                          xalign=0.5, valign=Gtk.Align.CENTER)
            box.append(row_box(
                i == 0,
                label(item["time"], "pk-time", valign=Gtk.Align.CENTER), badge,
                label(item["text"], hexpand=True, ellipsize=3, valign=Gtk.Align.CENTER),
                label(item["who"], "pk-row-sub", xalign=1.0, valign=Gtk.Align.CENTER)))
        self.activity.show([box])

    # ---- actions -----------------------------------------------------------

    def stop_button(self, action, label="Stop", secondary=False, tooltip=None):
        button = Gtk.Button(label=label, valign=Gtk.Align.CENTER, tooltip_text=tooltip)
        button.add_css_class("pk-btn")
        button.add_css_class("pk-secondary" if secondary else "pk-destructive")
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

    def helper_dialog(self):
        """
        The root helper names the owners of root's and other users' ports
        and spots servers that fail because their port is taken. Installing
        it goes through pkexec (a polkit password prompt).
        """
        pk = pkd.bundled_pk()
        if pk is None:
            self.toast("pk is not installed")
            return

        def status():
            try:
                out = subprocess.run([pk, "helper", "status", "--json"], capture_output=True, text=True, timeout=10)
                return json.loads(out.stdout).get("installed", False)
            except (OSError, ValueError, subprocess.SubprocessError):
                return False

        def show(installed):
            dialog = Adw.AlertDialog(
                heading="Privileged Helper",
                body=("Installed. pkd sees who owns every port and which servers fail because their port is taken."
                      if installed else
                      "A small root service that tells pkd who owns root's and other users' ports, and which "
                      "servers fail because their port is taken. It only reads; installing asks for your password."),
            )
            dialog.add_response("cancel", "Close")
            action = "remove" if installed else "install"
            dialog.add_response(action, "Remove" if installed else "Install")
            dialog.set_response_appearance(
                action, Adw.ResponseAppearance.DESTRUCTIVE if installed else Adw.ResponseAppearance.SUGGESTED)
            dialog.connect("response", lambda _d, r: r == action and self.run_helper(pk, installed))
            dialog.present(self)
        in_background(status, show)

    def run_helper(self, pk, installed):
        def work():
            # Root can't read inside a user's AppImage mount: copy out first
            stable = pkd.stable_copy(pk)
            verb = "uninstall" if installed else "install"
            done = subprocess.run(["pkexec", stable, "helper", verb], capture_output=True, text=True, timeout=120)
            return done.returncode, (done.stderr or done.stdout).strip()

        def done(result):
            if isinstance(result, Exception):
                self.toast(str(result))
                return
            code, text = result
            # 126/127: the password prompt was dismissed
            if code in (126, 127):
                self.toast("Cancelled")
            elif code != 0:
                self.toast(text.splitlines()[-1] if text else "The helper could not be changed")
            else:
                self.toast("Helper removed" if installed else "Helper installed")
                self.reload()
        in_background(work, done)

    def toast(self, text):
        self.toasts.add_toast(Adw.Toast(title=GLib.markup_escape_text(text), timeout=4))


class App(Adw.Application):
    def __init__(self):
        super().__init__(application_id=APP_ID, flags=Gio.ApplicationFlags.HANDLES_COMMAND_LINE)

    def do_command_line(self, command_line):
        # A second launch (from the tray) brings the open window forward;
        # --expose (the tray's "Expose…") also opens the Expose dialog
        window = self.get_active_window() or Window(self)
        window.present()
        if "--expose" in command_line.get_arguments()[1:]:
            window.expose_dialog()
        return 0


def main():
    return App().run(sys.argv)
