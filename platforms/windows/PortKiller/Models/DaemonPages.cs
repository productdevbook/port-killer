using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json.Nodes;

namespace PortKiller.Models;

/// <summary>
/// What the Services, Routes and Activity pages show, as plain rows built
/// from pkd's answers (services.list, routes.list, events.list)
/// </summary>
public sealed record DaemonRow(string Title, string Subtitle, string? Badge = null,
    string? Action = null, JsonObject? Target = null, string? RouteId = null, string? Copy = null)
{
    public bool HasAction => Action is not null;
    public bool HasBadge => !string.IsNullOrEmpty(Badge);
    public bool HasCopy => !string.IsNullOrEmpty(Copy);
}

public sealed record DaemonGroup(string Title, string Subtitle, IReadOnlyList<DaemonRow> Rows,
    string? Action = null, JsonObject? Target = null)
{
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
                    Target("service", JsonValue.Create((string?)s["id"])!)))
                .ToList();
            if (rows.Count == 0)
                continue;
            groups.Add(project is null
                ? new DaemonGroup(groups.Count == 0 ? "" : "Other", "", rows)
                : new DaemonGroup(projectName ?? "", ProjectSubtitle(project), rows,
                    rows.Count > 1 ? "Stop All" : null,
                    Target("project", JsonValue.Create((string?)project["id"])!)));
        }
        return groups;
    }

    public static string ServiceSubtitle(JsonNode service, DateTimeOffset now)
    {
        var parts = new List<string>
        {
            string.Join(" ", service["ports"]?.AsArray().Select(p => $":{p}") ?? []),
        };
        if (service["rss_bytes"]?.GetValue<long>() is > 0 and var rss)
            parts.Add(HumanBytes(rss));
        var up = Uptime(service["started_at"]?.GetValue<long>(), now);
        if (up.Length > 0)
            parts.Add($"up {up}");
        if (service["pid"] is { } pid)
            parts.Add($"pid {pid}");
        return string.Join(" · ", parts.Where(p => p.Length > 0));
    }

    public static string ProjectSubtitle(JsonNode project)
    {
        var parts = new List<string>();
        if ((string?)project["branch"] is { Length: > 0 } branch)
            parts.Add(branch);
        if ((string?)project["root"] is { Length: > 0 } root)
        {
            var home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
            parts.Add(home.Length > 0 && root.StartsWith(home + "\\", StringComparison.OrdinalIgnoreCase)
                ? "~" + root[home.Length..]
                : root);
        }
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

    /// <summary>Running first, newest first</summary>
    public static List<DaemonGroup> Routes(JsonNode? routes, string query)
    {
        static (bool, long) Order(JsonObject r)
        {
            var id = (string?)r["id"] ?? "";
            var n = long.TryParse(id[(id.LastIndexOf('-') + 1)..], out var v) ? v : 0;
            return (!ActiveStates.Contains((string?)r["state"]), -n);
        }

        var rows = (routes?.AsArray() ?? [])
            .OfType<JsonObject>()
            .OrderBy(r => Order(r).Item1).ThenBy(r => Order(r).Item2)
            .Where(r => query.Length == 0 || Matches(query, RouteTitle(r), r["address"]))
            .Select(r =>
            {
                var state = (string?)r["state"] ?? "";
                var detail = (string?)r["error"] ?? (string?)r["reason"] ?? (string?)r["address"];
                var active = ActiveStates.Contains(state);
                return new DaemonRow(
                    RouteTitle(r),
                    detail is null ? state : $"{state} · {detail}",
                    Action: active ? "Stop" : null,
                    RouteId: (string?)r["id"],
                    Copy: active ? (string?)r["address"] : null);
            })
            .ToList();
        return rows.Count == 0 ? [] : [new DaemonGroup("", "", rows)];
    }

    public static List<DaemonGroup> Activity(JsonNode? events, string query)
    {
        var rows = (events?.AsArray() ?? [])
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
                return new DaemonRow((string?)e["text"] ?? "", string.Join(" · ", parts));
            })
            .ToList();
        return rows.Count == 0 ? [] : [new DaemonGroup("", "", rows)];
    }
}
