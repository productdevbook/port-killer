using System;
using System.IO;
using System.IO.Pipes;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Threading;
using System.Threading.Tasks;

namespace PortKiller.Services;

/// <summary>
/// A long-lived connection to pkd: <see cref="Changed"/> fires when a port
/// opens, closes or is killed (and after every reconnect), <see cref="Alert"/>
/// when one of pkd's automations notifies. Reconnects while pkd is away.
/// Handlers run on a background thread.
/// </summary>
public sealed class PkdSubscription : IDisposable
{
    private readonly string _pipeName;
    private readonly CancellationTokenSource _stop = new();

    public event Action? Changed;
    /// <summary>After every (re)connect</summary>
    public event Action? Connected;
    public event Action<string, string>? Alert;

    /// <summary>Whether it is attached to a running pkd right now</summary>
    public bool IsConnected { get; private set; }

    public PkdSubscription(string pipeName)
    {
        _pipeName = pipeName;
    }

    public void Start() => _ = Task.Run(RunAsync);

    private async Task RunAsync()
    {
        var delay = TimeSpan.FromSeconds(1);
        while (!_stop.IsCancellationRequested)
        {
            if (await SessionAsync())
                delay = TimeSpan.FromSeconds(1);
            IsConnected = false;
            try
            {
                await Task.Delay(delay, _stop.Token);
            }
            catch (OperationCanceledException)
            {
                return;
            }
            delay = TimeSpan.FromSeconds(Math.Min(delay.TotalSeconds * 2, 10));
        }
    }

    /// <summary>One connection; true when it got as far as subscribing</summary>
    private async Task<bool> SessionAsync()
    {
        try
        {
            await using var pipe = new NamedPipeClientStream(".", _pipeName, PipeDirection.InOut, PipeOptions.Asynchronous);
            await pipe.ConnectAsync(500, _stop.Token);
            var request = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"subscribe\",\"params\":{\"topics\":[\"events\",\"alerts\",\"routes\"]}}\n";
            await pipe.WriteAsync(Encoding.UTF8.GetBytes(request), _stop.Token);
            await pipe.FlushAsync(_stop.Token);
            IsConnected = true;
            Connected?.Invoke();
            // Catch up on whatever changed while we were away
            Changed?.Invoke();

            using var reader = new StreamReader(pipe, Encoding.UTF8);
            while (await reader.ReadLineAsync(_stop.Token) is { } line)
            {
                if (string.IsNullOrWhiteSpace(line))
                    continue;
                var message = JsonNode.Parse(line);
                switch (message?["method"]?.GetValue<string>())
                {
                    case "event":
                    case "route":
                        Changed?.Invoke();
                        break;
                    case "alert":
                        var p = message["params"];
                        Alert?.Invoke(p?["title"]?.GetValue<string>() ?? "PortKiller", p?["body"]?.GetValue<string>() ?? "");
                        break;
                }
            }
            return true;
        }
        catch (Exception e) when (e is IOException or TimeoutException or OperationCanceledException or JsonException)
        {
            return IsConnected;
        }
    }

    public void Dispose()
    {
        _stop.Cancel();
    }
}
