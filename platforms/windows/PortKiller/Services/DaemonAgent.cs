using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Threading.Tasks;

namespace PortKiller.Services;

/// <summary>
/// The app ships pk.exe and pkd.exe next to itself. On launch it runs
/// <c>pk daemon install</c> (a logon task that also starts pkd now) unless
/// a daemon already answers, the same install the CLI does.
/// <c>RunDaemon: false</c> in settings.json removes it again.
/// </summary>
public static class DaemonAgent
{
    private static string Pk => Path.Combine(AppContext.BaseDirectory, "pk.exe");

    /// <summary>Whether this build carries pkd</summary>
    public static bool IsBundled =>
        File.Exists(Pk) && File.Exists(Path.Combine(AppContext.BaseDirectory, "pkd.exe"));

    private static CancellationTokenSource? _pendingSync;

    /// <summary>
    /// pkd holds the app's favorites and watched ports as of the last
    /// <c>pk migrate --sync</c>, so the app leaves those notifications to it
    /// </summary>
    public static bool Synced { get; private set; }

    /// <summary>
    /// Hand favorites and watched ports to pkd soon (a burst of saves makes
    /// one run): <c>pk migrate --sync</c> makes config.toml match settings.json
    /// </summary>
    public static void ScheduleSync()
    {
        if (!IsBundled)
            return;
        _pendingSync?.Cancel();
        var cts = _pendingSync = new CancellationTokenSource();
        _ = Task.Run(async () =>
        {
            try
            {
                await Task.Delay(800, cts.Token);
            }
            catch (OperationCanceledException)
            {
                return;
            }
            Synced = await PkAsync("migrate", "--sync", "--json");
        });
    }

    public static Task ApplyAsync(bool run, PkdClient client) => Task.Run(async () =>
    {
        if (!IsBundled)
            return;
        if (run)
        {
            if (client.IsRunning())
                return;
            await PkAsync("daemon", "install");
        }
        else
        {
            await PkAsync("daemon", "uninstall");
        }
    });

    /// <summary>
    /// Whether the privileged helper is installed (<c>pk helper status</c>).
    /// On Windows it lets pkd count bytes per port.
    /// </summary>
    public static async Task<bool> HelperInstalledAsync()
    {
        if (!IsBundled)
            return false;
        var (ok, output) = await RunAsync(["helper", "status", "--json"]);
        if (!ok)
            return false;
        try
        {
            return System.Text.Json.JsonDocument.Parse(output).RootElement.GetProperty("installed").GetBoolean();
        }
        catch (Exception e) when (e is System.Text.Json.JsonException or InvalidOperationException or KeyNotFoundException)
        {
            return false;
        }
    }

    /// <summary>Install or remove the helper; the app runs as administrator, which this needs</summary>
    public static Task<bool> SetHelperAsync(bool install) =>
        PkAsync("helper", install ? "install" : "uninstall");

    private static async Task<bool> PkAsync(params string[] args) => (await RunAsync(args)).Ok;

    private static async Task<(bool Ok, string Output)> RunAsync(string[] args)
    {
        var start = new ProcessStartInfo(Pk)
        {
            CreateNoWindow = true,
            UseShellExecute = false,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        };
        foreach (var a in args)
            start.ArgumentList.Add(a);
        try
        {
            using var p = Process.Start(start);
            if (p is null)
                return (false, "");
            var err = p.StandardError.ReadToEndAsync();
            var output = await p.StandardOutput.ReadToEndAsync();
            await p.WaitForExitAsync();
            if (p.ExitCode != 0)
                Debug.WriteLine($"pk {string.Join(' ', args)} failed: {await err}");
            return (p.ExitCode == 0, output);
        }
        catch (Exception e)
        {
            Debug.WriteLine($"pk {string.Join(' ', args)}: {e.Message}");
            return (false, "");
        }
    }
}
