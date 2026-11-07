"""The GTK4 / libadwaita window: Services, Ports, Routes and Activity from pkd.

Runs as its own process (`python3 -m src.gtk4`) because GTK3, which the tray
uses for its AppIndicator menu, and GTK4 can't share one.
"""
