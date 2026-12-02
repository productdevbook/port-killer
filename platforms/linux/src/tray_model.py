"""
What the tray menu lists, as plain data (no GTK): pkd's services grouped by
project, each as a name and its ":port". An AppIndicator can only show a
menu, so this is the Linux counterpart of the popover's grouped list.
"""
from .gtk4 import model

MAX_ROWS = 18


def menu_sections(inventory, limit=MAX_ROWS):
    """
    ([{"title": str, "rows": [{"id", "name", "port"}]}], hidden)
    Projects by name, services outside any project last under "Other";
    at most `limit` rows, `hidden` counts what was cut.
    """
    sections, shown, hidden = [], 0, 0
    for project, services in model.service_groups(inventory):
        rows = []
        for s in services:
            if shown >= limit:
                hidden += 1
                continue
            shown += 1
            rows.append({"id": s["id"], "name": s["name"], "port": model.service_ports(s)})
        if rows:
            sections.append({"title": project["name"] if project else "Other", "rows": rows})
    return sections, hidden
