using System;
using System.Diagnostics;
using System.IO;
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

    private static async Task PkAsync(params string[] args)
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
                return;
            var err = p.StandardError.ReadToEndAsync();
            await p.StandardOutput.ReadToEndAsync();
            await p.WaitForExitAsync();
            if (p.ExitCode != 0)
                Debug.WriteLine($"pk {string.Join(' ', args)} failed: {await err}");
        }
        catch (Exception e)
        {
            Debug.WriteLine($"pk {string.Join(' ', args)}: {e.Message}");
        }
    }
}
