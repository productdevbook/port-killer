using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Pipes;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using System.Threading;
using System.Threading.Tasks;
using PortKiller.Models;

namespace PortKiller.Services;

/// <summary>
/// Talks to pkd, the PortKiller daemon, over its named pipe:
/// newline-delimited JSON-RPC 2.0, one short connection per call.
/// Every method returns null when pkd is not running, so callers fall back
/// to scanning in-process.
/// </summary>
public class PkdClient
{
    private static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };

    /// <summary>
    /// pkd's pipe for this user: <c>%PORTKILLER_SOCKET%</c>, else <c>portkiller-%USERNAME%</c>
    /// </summary>
    public string PipeName { get; }

    public TimeSpan Timeout { get; init; } = TimeSpan.FromSeconds(3);

    public PkdClient() : this(DefaultPipeName()) { }

    public PkdClient(string pipeName) => PipeName = pipeName;

    public static string DefaultPipeName()
    {
        var over = Environment.GetEnvironmentVariable("PORTKILLER_SOCKET");
        if (!string.IsNullOrEmpty(over))
            return over;
        var user = Environment.GetEnvironmentVariable("USERNAME");
        return $"portkiller-{(string.IsNullOrEmpty(user) ? "default" : user)}";
    }

    public bool IsRunning()
    {
        try
        {
            using var pipe = new NamedPipeClientStream(".", PipeName, PipeDirection.InOut);
            pipe.Connect(300);
            return true;
        }
        catch
        {
            return false;
        }
    }

    /// <summary>Listening TCP ports, or null without pkd</summary>
    public async Task<List<PortInfo>?> ListPortsAsync()
    {
        List<PortRow>? rows;
        try
        {
            rows = await CallAsync<List<PortRow>>("ports.list", new { all = true });
        }
        catch (PkdException)
        {
            return null;
        }
        return rows?
            .Where(r => r.Protocol == "tcp" && r.Pid is not null)
            .Select(r => r.ToPortInfo())
            .ToList();
    }

    /// <summary>Stop a process (and its children) through pkd, so it shows in the activity log</summary>
    public async Task<KillOutcome?> KillAsync(int pid, bool force)
    {
        // A graceful kill waits up to 2.5 s per process before forcing
        return await CallAsync<KillOutcome>("kill", new
        {
            target = new { type = "pid", value = pid },
            mode = force ? "force" : "graceful",
            tree = true,
            client = "tray",
        }, TimeSpan.FromSeconds(15));
    }

    /// <summary>
    /// Call a method. Null when pkd can't be reached. Once the request is
    /// sent, an error answer, a timeout or a dropped pipe throws
    /// <see cref="PkdException"/>: pkd may be acting on it, so callers must
    /// not redo the work themselves.
    /// </summary>
    public async Task<T?> CallAsync<T>(string method, object? parameters, TimeSpan? timeout = null) where T : class
    {
        NamedPipeClientStream pipe;
        try
        {
            pipe = new NamedPipeClientStream(".", PipeName, PipeDirection.InOut, PipeOptions.Asynchronous);
            await pipe.ConnectAsync(300);
        }
        catch (Exception e) when (e is TimeoutException or IOException)
        {
            return null;
        }

        using var cts = new CancellationTokenSource(timeout ?? Timeout);

        await using (pipe)
        {
            try
            {
                var request = JsonSerializer.Serialize(new { jsonrpc = "2.0", id = 1, method, @params = parameters }, Json);
                var bytes = Encoding.UTF8.GetBytes(request + "\n");
                await pipe.WriteAsync(bytes, cts.Token);
                await pipe.FlushAsync(cts.Token);

                using var reader = new StreamReader(pipe, Encoding.UTF8, false, 64 * 1024, leaveOpen: true);
                while (true)
                {
                    var line = await reader.ReadLineAsync(cts.Token);
                    if (line is null)
                        throw new PkdException(-1, "pkd closed the connection");
                    if (string.IsNullOrWhiteSpace(line))
                        continue;
                    var message = JsonNode.Parse(line);
                    // Skip pushed notifications; ours carries id 1
                    if (message?["id"]?.GetValue<int>() != 1)
                        continue;
                    if (message["error"] is JsonNode error)
                        throw new PkdException(error["code"]?.GetValue<int>() ?? 0, error["message"]?.GetValue<string>() ?? "error");
                    return message["result"].Deserialize<T>(Json);
                }
            }
            catch (IOException e)
            {
                throw new PkdException(-1, e.Message);
            }
            catch (OperationCanceledException)
            {
                throw new PkdException(-1, $"no answer to {method}");
            }
        }
    }

    public sealed class PortRow
    {
        public int Port { get; set; }
        public string Protocol { get; set; } = "";
        public string Address { get; set; } = "";
        public int? Pid { get; set; }
        public ProcessRow? Process { get; set; }
        public string? Service { get; set; }
        public string? Project { get; set; }
        /// <summary>Hosts-file names for the address (kubefwd and the like)</summary>
        public List<string>? Hosts { get; set; }

        public PortInfo ToPortInfo()
        {
            var port = PortInfo.Active(
                port: Port,
                pid: Pid ?? 0,
                processName: Process?.Name ?? "unknown",
                address: Hosts is { Count: > 0 } ? Hosts[0] : Address,
                user: Process?.User ?? "-",
                command: Process?.Command ?? "");
            port.IsKilling = false;
            port.IsConfirmingKill = false;
            return port;
        }
    }

    public sealed class ProcessRow
    {
        public string Name { get; set; } = "";
        public string Command { get; set; } = "";
        public string? User { get; set; }
    }

    public sealed class KillOutcome
    {
        public List<int> Stopped { get; set; } = new();
        public List<KillFailure> Failed { get; set; } = new();
        public bool Succeeded => Failed.Count == 0 && Stopped.Count > 0;
    }

    public sealed class KillFailure
    {
        public int? Pid { get; set; }
        public string Error { get; set; } = "";
    }
}

public class PkdException(int code, string message) : Exception(message)
{
    public int Code { get; } = code;
}
