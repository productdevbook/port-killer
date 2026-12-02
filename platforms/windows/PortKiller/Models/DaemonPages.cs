using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json.Nodes;

namespace PortKiller.Models;

/// <summary>
/// What the Services, Routes and Activity pages show, as plain rows built
/// from pkd's answers (services.list, routes.list, events.list)
/// </summary>
/// <summary>A route or address chip; Kind picks the colors: local, public, tailnet or cluster</summary>
public sealed record DaemonChip(string Label, string Kind, bool Arrow = false);

public sealed record DaemonRow(string Title, string Subtitle, string? Badge = null,
    string? Action = null, JsonObject? Target = null, string? RouteId = null, string? Copy = null)
{
    /// <summary>Which row template draws it: plain, service, route or event</summary>
    public string Layout { get; init; } = "plain";
    /// <summary>Status dot: up, warn, down or stopped. Always paired with text in the row</summary>
    public string Dot { get; init; } = "stopped";
    public string Port { get; init; } = "";
    public IReadOnlyList<DaemonChip> Chips { get; init; } = [];
    /// <summary>Uptime or time, monospace at the right</summary>
    public string Meta { get; init; } = "";
    /// <summary>Activity badge: OPEN, CLOSE, CRASH, RULE, ROUTE or CLASH</summary>
    public string Kind { get; init; } = "";
    public string By { get; init; } = "";

    public bool HasAction => Action is not null;
    public bool HasBadge => !string.IsNullOrEmpty(Badge);
    public bool HasCopy => !string.IsNullOrEmpty(Copy);
    public bool HasPort => Port.Length > 0;
}

public sealed record DaemonGroup(string Title, string Subtitle, IReadOnlyList<DaemonRow> Rows,
    string? Action = null, JsonObject? Target = null)
{
    /// <summary>The title stands above the card, as a day heading, instead of inside it</summary>
    public bool Heading { get; init; }
    public bool HasCardHeader => HasTitle && !Heading;
    public bool HasTitle => !string.IsNullOrEmpty(Title);
    public bool HasSubtitle => !string.IsNullOrEmpty(Subtitle);
    public bool HasAction => Action is not null;
}

public static class DaemonPages
{
    public static readonly string[] ActiveStates = ["starting", "live", "reconnecting"];

    public static readonly Dictionary<string, string> Providers = new()
    {
        ["cloudflare_quick"] = "Cloudflare quick",
        ["cloudflare_named"] = "Cloudflare named",
        ["tailscale_serve"] = "Tailscale serve",
        ["tailscale_funnel"] = "Tailscale funnel",
        ["ngrok"] = "ngrok",
    };

    public static bool Matches(string query, params object?[] fields)
    {
        var hay = string.Join(" ", fields.Where(f => f is not null)).ToLowerInvariant();
        return query.ToLowerInvariant().Split(' ', StringSplitOptions.RemoveEmptyEntries).All(hay.Contains);
    }

    public static string HumanBytes(long bytes)
    {
        double n = bytes;
        foreach (var unit in new[] { "B", "KB", "MB" })
        {
            if (n < 1024)
                return unit == "B" ? $"{n:0} B" : $"{n:0.0} {unit}";
            n /= 1024;
        }
        return $"{n:0.0} GB";
    }

    public static string Uptime(long? startedAt, DateTimeOffset now)
    {
        if (startedAt is not > 0)
            return "";
        var seconds = Math.Max(0, now.ToUnixTimeSeconds() - startedAt.Value);
        foreach (var (size, unit) in new[] { (86400L, "d"), (3600L, "h"), (60L, "m") })
            if (seconds >= size)
                return $"{seconds / size}{unit}";
        return $"{seconds}s";
    }

    static JsonObject Target(string type, JsonNode value) => new() { ["type"] = type, ["value"] = value };

    /// <summary>Projects by name with their services, services outside a project last</summary>
    public static List<DaemonGroup> Services(JsonNode? inventory, string query, DateTimeOffset now)
    {
        var projects = (inventory?["projects"]?.AsArray() ?? [])
            .OfType<JsonObject>()
            .ToDictionary(p => (string)p["id"]!, p => p);
        var groups = new List<DaemonGroup>();
        var services = (inventory?["services"]?.AsArray() ?? []).OfType<JsonObject>().ToList();

        IEnumerable<IGrouping<string?, JsonObject>> byProject = services
            .GroupBy(s => s["project_id"]?.GetValue<string>() is { } id && projects.ContainsKey(id) ? id : null)
            .OrderBy(g => g.Key is null)
            .ThenBy(g => g.Key is null ? "" : ((string)projects[g.Key]["name"]!).ToLowerInvariant());

        foreach (var g in byProject)
        {
            var project = g.Key is null ? null : projects[g.Key];
            var projectName = (string?)project?["name"];
            var keepAll = project is not null && query.Length > 0 && Matches(query, projectName);
            var rows = g
                .Where(s => query.Length == 0 || keepAll || Matches(query, s["name"], s["runtime"],
                    string.Join(" ", s["ports"]?.AsArray().Select(p => p?.ToString()) ?? [])))
                .OrderBy(s => (string?)s["name"])
                .Select(s => new DaemonRow(
                    (string?)s["name"] ?? "",
                    ServiceSubtitle(s, now),
                    (string?)s["runtime"] is { } rt && rt != "unknown" ? rt : null,
                    "Stop",
                    Target("service", JsonValue.Create((string?)s["id"])!))
                {
                    Layout = "service",
                    Dot = "up",
                    Port = s["ports"]?.AsArray().FirstOrDefault()?.ToString() is { } first ? ":" + first : "",
                    Chips = (s["ports"]?.AsArray() ?? []).Select(p => new DaemonChip($"localhost:{p}", "local")).ToList(),
                    Meta = Uptime(s["started_at"]?.GetValue<long>(), now),
                })
                .ToList();
            if (rows.Count == 0)
                continue;
            groups.Add(project is null
                ? new DaemonGroup(groups.Count == 0 ? "" : "Other", "", rows)
                : new DaemonGroup(projectName ?? "", ProjectSubtitle(project, rows.Count), rows,
                    rows.Count > 1 ? "Stop All" : null,
                    Target("project", JsonValue.Create((string?)project["id"])!)));
        }
        return groups;
    }

    public static string ServiceSubtitle(JsonNode service, DateTimeOffset now)
    {
        var parts = new List<string>();
        if ((string?)service["runtime"] is { Length: > 0 } runtime && runtime != "unknown")
            parts.Add(runtime);
        if (service["rss_bytes"]?.GetValue<long>() is > 0 and var rss)
            parts.Add(HumanBytes(rss));
        if (service["pid"] is { } pid)
            parts.Add($"pid {pid}");
        return string.Join(" · ", parts);
    }

    public static string ProjectSubtitle(JsonNode project, int services = 0)
    {
        var parts = new List<string>();
        if ((string?)project["root"] is { Length: > 0 } root)
        {
            var home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            parts.Add(home.Length > 0 && root.StartsWith(home + "\\", StringComparison.OrdinalIgnoreCase)
                ? "~" + root[home.Length..]
                : root);
        }
        if ((string?)project["branch"] is { Length: > 0 } branch)
            parts.Add(branch);
        if (services > 0)
            parts.Add(services == 1 ? "1 service" : $"{services} services");
        return string.Join(" · ", parts);
    }

    public static string RouteTitle(JsonNode route)
    {
        var spec = route["spec"];
        var via = (string?)spec?["via"] ?? "";
        var provider = via switch
        {
            "kubectl" => $"kubectl {spec?["resource"]}:{spec?["remote_port"]}",
            "custom" => (string?)spec?["provider"] ?? "custom",
            _ => Providers.GetValueOrDefault(via, via),
        };
        return $":{spec?["local_port"]}  {provider}";
    }

    static string ChipKindFor(JsonNode? spec) => (string?)spec?["via"] switch
    {
        "tailscale_serve" => "tailnet",
        "kubectl" => "cluster",
        _ => "public",
    };

    static string ProviderLabel(JsonNode? spec)
    {
        var via = (string?)spec?["via"] ?? "";
        return via switch
        {
            "kubectl" => "kubectl",
            "custom" => (string?)spec?["provider"] ?? "custom",
            _ => Providers.GetValueOrDefault(via, via),
        };
    }

    static string RouteDot(string state) => state switch
    {
        "live" => "up",
        "starting" or "reconnecting" => "warn",
        "failed" => "down",
        _ => "stopped",
    };

    /// <summary>Running first, newest first; exposed ports and cluster forwards in their own groups</summary>
    public static List<DaemonGroup> Routes(JsonNode? routes, string query)
    {
        static (bool, long) Order(JsonObject r)
        {
            var id = (string?)r["id"] ?? "";
            var n = long.TryParse(id[(id.LastIndexOf('-') + 1)..], out var v) ? v : 0;
            return (!ActiveStates.Contains((string?)r["state"]), -n);
        }

        var all = (routes?.AsArray() ?? [])
            .OfType<JsonObject>()
            .OrderBy(r => Order(r).Item1).ThenBy(r => Order(r).Item2)
            .Where(r => query.Length == 0 || Matches(query, RouteTitle(r), r["address"]))
            .ToList();

        DaemonRow ToRow(JsonObject r)
        {
            var state = (string?)r["state"] ?? "";
            var spec = r["spec"];
            var detail = (string?)r["error"] ?? (string?)r["reason"] ?? (string?)r["address"];
            var active = ActiveStates.Contains(state);
            var local = new DaemonChip($"localhost:{spec?["local_port"]}", "local");
            var via = new DaemonChip(ProviderLabel(spec), ChipKindFor(spec));
            var path = (string?)spec?["via"] == "kubectl"
                ? new[] { new DaemonChip($"{spec?["resource"]}:{spec?["remote_port"]}", "cluster"), via, local }
                : new[] { local, via }.Concat(
                    (string?)r["address"] is { Length: > 0 } address ? [new DaemonChip(address, ChipKindFor(spec))] : []).ToArray();
            var chips = path.Select((c, i) => c with { Arrow = i < path.Length - 1 }).ToList();
            return new DaemonRow(
                RouteTitle(r),
                detail is null ? state : $"{state} · {detail}",
                Action: active ? "Stop" : null,
                RouteId: (string?)r["id"],
                Copy: active ? (string?)r["address"] : null)
            {
                Layout = "route",
                Dot = RouteDot(state),
                Chips = chips,
            };
        }

        var groups = new List<DaemonGroup>();
        var outbound = all.Where(r => (string?)r["direction"] != "inbound").Select(ToRow).ToList();
        var inbound = all.Where(r => (string?)r["direction"] == "inbound").Select(ToRow).ToList();
        if (inbound.Count == 0)
            return outbound.Count == 0 ? [] : [new DaemonGroup("", "", outbound)];
        if (outbound.Count > 0)
            groups.Add(new DaemonGroup("Exposed from this PC", "", outbound));
        groups.Add(new DaemonGroup("Cluster forwards", "kubectl port-forward to localhost", inbound));
        return groups;
    }

    static string EventBadge(string? kind) => kind switch
    {
        "opened" => "OPEN",
        "closed" => "CLOSE",
        "killed" => "CRASH",
        "clash" => "CLASH",
        "rule" => "RULE",
        "route" => "ROUTE",
        _ => (kind ?? "").ToUpperInvariant(),
    };

    static string DayTitle(DateTimeOffset at, DateTimeOffset now)
    {
        var days = (now.Date - at.Date).Days;
        return days switch
        {
            0 => "Today",
            1 => "Yesterday",
            _ => at.ToString("dddd, d MMMM"),
        };
    }

    public static List<DaemonGroup> Activity(JsonNode? events, string query)
    {
        var now = DateTimeOffset.Now;
        return (events?.AsArray() ?? [])
            .OfType<JsonObject>()
            .Where(e => query.Length == 0 || Matches(query, e["text"], e["process"], e["kind"]))
            .Select(e =>
            {
                var at = DateTimeOffset.FromUnixTimeMilliseconds(e["at"]?.GetValue<long>() ?? 0).ToLocalTime();
                var actor = e["actor"];
                var who = (string?)actor?["type"] switch
                {
                    "user" => $"via {actor?["name"]}",
                    "automation" => $"rule {actor?["name"]}",
                    _ => null,
                };
                var parts = new[] { at.ToString("HH:mm:ss"), (string?)e["kind"], who }.Where(p => !string.IsNullOrEmpty(p));
                var row = new DaemonRow((string?)e["text"] ?? "", string.Join(" · ", parts))
                {
                    Layout = "event",
                    Kind = EventBadge((string?)e["kind"]),
                    Meta = at.ToString("HH:mm"),
                    By = who ?? "",
                };
                return (Day: DayTitle(at, now), Row: row);
            })
            .GroupBy(x => x.Day)
            .Select(g => new DaemonGroup(g.Key, "", g.Select(x => x.Row).ToList()) { Heading = true })
            .ToList();
    }
}
