using System.Diagnostics;
using System.IO;
using System.Text.Json;

namespace PortKiller.Services;

/// <summary>
/// The cloudflared processes this app started, kept on disk so a crashed
/// session's leftovers can be stopped on the next launch without touching
/// tunnels started by hand, by other tools or by pkd (#131). Each entry is a
/// PID with its start time, so a reused PID is never killed.
/// </summary>
public sealed class OwnedProcesses
{
    public sealed record Entry(int Pid, long StartedAt);

    public static readonly OwnedProcesses Shared = new(Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
        "PortKiller", "owned-processes.json"));

    private readonly string _file;
    private readonly object _lock = new();

    public OwnedProcesses(string file) => _file = file;

    public void Record(Process process)
    {
        if (StartedAt(process) is not { } started)
            return;
        Update(entries => entries.Add(new Entry(process.Id, started)));
    }

    public void Forget(int pid) => Update(entries => entries.RemoveAll(e => e.Pid == pid));

    /// <summary>Kills the recorded processes that are still the same process; forgets them all</summary>
    public List<int> KillLeftovers()
    {
        var killed = new List<int>();
        Update(entries =>
        {
            foreach (var entry in entries)
            {
                try
                {
                    using var process = Process.GetProcessById(entry.Pid);
                    if (StartedAt(process) == entry.StartedAt)
                    {
                        process.Kill();
                        killed.Add(entry.Pid);
                    }
                }
                catch
                {
                    // Gone already, or not ours to touch
                }
            }
            entries.Clear();
        });
        return killed;
    }

    private static long? StartedAt(Process process)
    {
        try { return process.StartTime.ToUniversalTime().Ticks; }
        catch { return null; }
    }

    private void Update(Action<List<Entry>> change)
    {
        lock (_lock)
        {
            var entries = Load();
            change(entries);
            try
            {
                if (entries.Count == 0)
                {
                    File.Delete(_file);
                    return;
                }
                Directory.CreateDirectory(Path.GetDirectoryName(_file)!);
                File.WriteAllText(_file, JsonSerializer.Serialize(entries));
            }
            catch (Exception ex)
            {
                Debug.WriteLine($"Cannot save {_file}: {ex.Message}");
            }
        }
    }

    private List<Entry> Load()
    {
        try { return JsonSerializer.Deserialize<List<Entry>>(File.ReadAllText(_file)) ?? []; }
        catch { return []; }
    }
}
