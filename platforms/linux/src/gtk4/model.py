"""
What the GTK4 window shows, as plain data: grouping, labels and filters
over pkd's answers. No GTK here, so it is tested on its own.
"""
import os
import time


def human_bytes(n):
    """1536 -> '1.5 KB'"""
    n = float(n or 0)
    for unit in ("B", "KB", "MB", "GB"):
        if n < 1024 or unit == "GB":
            return f"{n:.0f} {unit}" if unit == "B" else f"{n:.1f} {unit}"
        n /= 1024
    return f"{n:.1f} GB"


def uptime(started_at, now=None):
    """Largest unit only: '3h', '12m'; '' when unknown"""
    if not started_at:
        return ""
    seconds = max(0, int((now or time.time()) - started_at))
    for size, unit in ((86400, "d"), (3600, "h"), (60, "m")):
        if seconds >= size:
            return f"{seconds // size}{unit}"
    return f"{seconds}s"


def matches(query, *fields):
    """Every word of the query appears in one of the fields"""
    hay = " ".join(str(f) for f in fields if f is not None).lower()
    return all(word in hay for word in query.lower().split())


def service_groups(inventory, query=""):
    """
    [(project or None, [service, ...])]: projects by name, services by name,
    services outside any project last. A project matching the query keeps
    all its services.
    """
    inventory = inventory or {}
    projects = {p["id"]: p for p in inventory.get("projects", [])}
    by_project = {}
    for s in inventory.get("services", []):
        key = s.get("project_id") if s.get("project_id") in projects else None
        by_project.setdefault(key, []).append(s)

    groups = []
    for pid in sorted((k for k in by_project if k), key=lambda k: (projects[k]["name"].lower(), k)):
        groups.append((projects[pid], by_project[pid]))
    if None in by_project:
        groups.append((None, by_project[None]))

    out = []
    for project, services in groups:
        if query and not (project and matches(query, project["name"])):
            services = [s for s in services
                        if matches(query, s["name"], s.get("runtime"), *s.get("ports", []))]
        if services:
            out.append((project, sorted(services, key=lambda s: s["name"])))
    return out


def service_subtitle(service, now=None):
    parts = [" ".join(f":{p}" for p in service.get("ports", []))]
    if service.get("rss_bytes"):
        parts.append(human_bytes(service["rss_bytes"]))
    up = uptime(service.get("started_at"), now)
    if up:
        parts.append(f"up {up}")
    if service.get("pid"):
        parts.append(f"pid {service['pid']}")
    return " · ".join(parts)


def service_ports(service):
    """':3000 :3001' (monospace, bold in the row)"""
    return " ".join(f":{p}" for p in service.get("ports", []))


def service_sub(service):
    """Under the name: runtime, memory, pid (the port and uptime have their own columns)"""
    runtime = service.get("runtime")
    parts = [runtime if runtime and runtime != "unknown" else ""]
    if service.get("rss_bytes"):
        parts.append(human_bytes(service["rss_bytes"]))
    if service.get("pid"):
        parts.append(f"pid {service['pid']}")
    return " · ".join(p for p in parts if p)


def project_meta(project, count):
    """Monospace line in a project card header: branch · folder · n services"""
    parts = [project_subtitle(project)] if project_subtitle(project) else []
    parts.append(f"{count} service{'' if count == 1 else 's'}")
    return " · ".join(parts)


def project_subtitle(project):
    parts = []
    if project.get("branch"):
        parts.append(project["branch"])
    if project.get("root"):
        root = project["root"]
        home = os.path.expanduser("~")
        parts.append("~" + root[len(home):] if root.startswith(home + "/") else root)
    return " · ".join(parts)


def port_rows(rows, query=""):
    """One row per (port, pid), TCP only, owner known first"""
    seen, out = set(), []
    for r in rows or []:
        if r.get("protocol") != "tcp" or (r["port"], r.get("pid")) in seen:
            continue
        seen.add((r["port"], r.get("pid")))
        process = r.get("process") or {}
        name = process.get("name") or "unknown"
        if query and not matches(query, r["port"], name, process.get("command"), r.get("project")):
            continue
        out.append({
            "port": r["port"],
            "pid": r.get("pid"),
            "process": name,
            "user": process.get("user") or "",
            "address": r.get("address") or "",
            # No known owner, or root's: shown dimmed
            "system": not r.get("pid") or process.get("user") == "root",
            "title": f":{r['port']}  {name}",
            "subtitle": " · ".join(x for x in (
                r.get("project"),
                f"pid {r['pid']}" if r.get("pid") else "owner unknown",
                process.get("user"),
                r.get("address"),
            ) if x),
        })
    return sorted(out, key=lambda r: r["port"])


PROVIDERS = {
    "cloudflare_quick": "Cloudflare quick",
    "cloudflare_named": "Cloudflare named",
    "tailscale_serve": "Tailscale serve",
    "tailscale_funnel": "Tailscale funnel",
    "ngrok": "ngrok",
}

ACTIVE = ("starting", "live", "reconnecting")


def route_title(route):
    spec = route.get("spec", {})
    via = spec.get("via", "")
    if via == "kubectl":
        provider = f"kubectl {spec.get('resource', '')}:{spec.get('remote_port', '')}"
    elif via == "custom":
        provider = spec.get("provider") or "custom"
    else:
        provider = PROVIDERS.get(via, via)
    return f":{spec.get('local_port')}  {provider}"


def route_subtitle(route):
    detail = route.get("error") or route.get("reason") or route.get("address") or ""
    return f"{route.get('state', '')}{' · ' + detail if detail else ''}"


def sorted_routes(routes):
    """Running first, newest first"""
    def key(r):
        n = r.get("id", "").rsplit("-", 1)[-1]
        return (r.get("state") not in ACTIVE, -(int(n) if n.isdigit() else 0))
    return sorted(routes or [], key=key)


def event_row(event):
    at = time.strftime("%H:%M:%S", time.localtime(event.get("at", 0) / 1000))
    actor = event.get("actor") or {}
    who = {"user": "via {}", "automation": "rule {}"}.get(actor.get("type"), "")
    who = who.format(actor.get("name", "")) if who else ""
    word, css = event_badge(event.get("kind"))
    return {
        "time": at,
        "badge": word,
        "badge_class": css,
        "who": who,
        "text": event.get("text", ""),
        "title": event.get("text", ""),
        "subtitle": " · ".join(x for x in (at, event.get("kind"), who) if x),
    }


def event_badge(kind):
    """(word, css class) of an activity kind badge"""
    return BADGES.get(kind, ((kind or "event").upper()[:6], ""))


BADGES = {
    "opened": ("OPEN", "open"), "closed": ("CLOSE", ""), "killed": ("KILL", "crash"),
    "clash": ("CLASH", "clash"), "rule": ("RULE", "rule"), "route": ("ROUTE", "route"),
}


# ---- routes as chips -------------------------------------------------------

# Where a route can be reached from decides its chip color
ROUTE_KIND = {
    "cloudflare_quick": "public", "cloudflare_named": "public",
    "tailscale_funnel": "public", "ngrok": "public",
    "tailscale_serve": "tailnet", "kubectl": "cluster",
}


def route_kind(route):
    """'public', 'tailnet', 'cluster' or 'local' (a custom provider is public: it exposes a port)"""
    via = route.get("spec", {}).get("via", "")
    return ROUTE_KIND.get(via, "public" if via == "custom" else "local")


def address_label(address):
    """'https://a.trycloudflare.com/' -> 'a.trycloudflare.com'"""
    return (address or "").split("://", 1)[-1].rstrip("/")


def routes_by_port(routes):
    """{local port: [(kind, label)]} for routes that are up, for the chips on service rows"""
    out = {}
    for r in sorted_routes(routes):
        if r.get("state") not in ACTIVE:
            continue
        port = r.get("spec", {}).get("local_port")
        label = address_label(r.get("address")) or route_title(r).split("  ", 1)[-1]
        out.setdefault(port, []).append((route_kind(r), label))
    return out


STATE_DOT = {"live": "up", "starting": "warn", "reconnecting": "warn", "failed": "down", "stopped": "stopped"}


def route_parts(route):
    """The from -> via -> to of a route row, and its status dot + word"""
    spec = route.get("spec", {})
    state = route.get("state", "")
    return {
        "from": f"localhost:{spec.get('local_port')}",
        "via": route_title(route).split("  ", 1)[-1],
        "to": address_label(route.get("address")),
        "kind": route_kind(route),
        "dot": STATE_DOT.get(state, "stopped"),
        "state": route_subtitle(route) if state in ("failed", "stopped") else state,
    }
