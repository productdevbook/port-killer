using System;
using System.Text.Json.Nodes;
using System.Threading.Tasks;
using System.Windows;

namespace PortKiller.Services;

/// <summary>The pkd calls that the main window and the tray flyout share</summary>
public static class DaemonActions
{
    /// <summary>Stop a service or project through pkd; failures are shown in a message box</summary>
    public static async Task StopAsync(PkdClient pkd, JsonObject target, string what, Window? owner)
    {
        void Warn(string text)
        {
            if (owner is not null)
                MessageBox.Show(owner, text, $"Could not stop {what}", MessageBoxButton.OK, MessageBoxImage.Warning);
            else
                MessageBox.Show(text, $"Could not stop {what}", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
        try
        {
            var outcome = await pkd.CallAsync<JsonNode>("kill", new
            {
                target = target.DeepClone(),
                mode = "graceful",
                tree = true,
                client = "tray",
            }, TimeSpan.FromSeconds(15));
            if (outcome?["failed"]?.AsArray() is { Count: > 0 } failed)
                Warn($"{failed[0]?["error"]}");
        }
        catch (PkdException ex)
        {
            Warn(ex.Message);
        }
    }
}
