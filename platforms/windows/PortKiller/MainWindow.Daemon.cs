using System;
using System.Linq;
using System.Text.Json.Nodes;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;
using Microsoft.Extensions.DependencyInjection;
using PortKiller.Models;
using PortKiller.Services;

namespace PortKiller;

/// <summary>
/// The pages that only exist with pkd: Services by project, Routes and
/// Activity. Reloaded when pkd pushes a change and every few seconds while shown.
/// </summary>
public partial class MainWindow
{
    private SidebarItem? _daemonPage;
    private JsonNode? _daemonData;
    private DispatcherTimer? _daemonTimer;
    private bool _daemonLoading;

    private PkdClient Pkd => App.Services.GetRequiredService<PkdClient>();

    private void ShowDaemonPage(SidebarItem page)
    {
        _daemonPage = page;
        _daemonData = null;
        DaemonHeader.Text = page.GetTitle();
        ExposeForm.Visibility = page == SidebarItem.Routes ? Visibility.Visible : Visibility.Collapsed;
        if (page == SidebarItem.Routes && ExposeViaCombo.Items.Count == 0)
        {
            ExposeViaCombo.ItemsSource = DaemonPages.Providers.ToList();
            ExposeViaCombo.SelectedIndex = 0;
        }
        DaemonPanel.Visibility = Visibility.Visible;
        RenderDaemonPage();

        if (_daemonTimer is null)
        {
            _daemonTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(5) };
            _daemonTimer.Tick += (_, _) => _ = ReloadDaemonPageAsync();
            _viewModel.DaemonChanged += () => Dispatcher.InvokeAsync(() => ReloadDaemonPageAsync());
        }
        _daemonTimer.Start();
        _ = ReloadDaemonPageAsync();
    }

    private bool DaemonPageShown => DaemonPanel.Visibility == Visibility.Visible && _daemonPage is not null;

    private async Task ReloadDaemonPageAsync()
    {
        if (!DaemonPageShown)
        {
            _daemonTimer?.Stop();
            return;
        }
        if (_daemonLoading)
            return;
        _daemonLoading = true;
        var page = _daemonPage;
        try
        {
            var (method, args) = page switch
            {
                SidebarItem.Services => ("services.list", (object?)null),
                SidebarItem.Routes => ("routes.list", null),
                _ => ("events.list", new { limit = 200 }),
            };
            var data = await Pkd.CallAsync<JsonNode>(method, args);
            if (page != _daemonPage)
                return;
            _daemonData = data;
            RenderDaemonPage(reachable: data is not null);
        }
        catch (PkdException e)
        {
            System.Diagnostics.Debug.WriteLine($"pkd: {e.Message}");
        }
        finally
        {
            _daemonLoading = false;
        }
    }

    private void RenderDaemonPage(bool reachable = true)
    {
        var query = SearchBox.Text.Trim();
        var groups = _daemonPage switch
        {
            SidebarItem.Services => DaemonPages.Services(_daemonData, query, DateTimeOffset.Now),
            SidebarItem.Routes => DaemonPages.Routes(_daemonData, query),
            _ => DaemonPages.Activity(_daemonData, query),
        };
        DaemonGroupsView.ItemsSource = groups;
        DaemonEmptyState.Visibility = groups.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        (DaemonEmptyTitle.Text, DaemonEmptyBody.Text) = (reachable, _daemonPage) switch
        {
            (false, _) => ("PortKiller's daemon is not running", "These pages come from pkd. Start it with: pk daemon install"),
            (_, SidebarItem.Services) => ("No Services", "Dev servers, databases and containers show up here, grouped by project"),
            (_, SidebarItem.Routes) => ("No Routes", "Share a port with Expose above, or forward a cluster service with pk forward"),
            _ => ("No Activity", "Ports opening, closing and being killed show up here"),
        };
    }

    private void DaemonStop_Click(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: JsonObject target } button && button.DataContext is DaemonGroup group)
            _ = StopThroughDaemonAsync(target, group.Title);
    }

    private void DaemonRowAction_Click(object sender, RoutedEventArgs e)
    {
        if (sender is not Button { Tag: DaemonRow row })
            return;
        if (row.RouteId is { } id)
            _ = RunDaemonAsync("routes.stop", new { id }, $"Could not stop {row.Title.Trim()}");
        else if (row.Target is { } target)
            _ = StopThroughDaemonAsync(target, row.Title);
    }

    private async Task StopThroughDaemonAsync(JsonObject target, string what)
    {
        try
        {
            var outcome = await Pkd.CallAsync<JsonNode>("kill", new
            {
                target = target.DeepClone(),
                mode = "graceful",
                tree = true,
                client = "tray",
            }, TimeSpan.FromSeconds(15));
            if (outcome?["failed"]?.AsArray() is { Count: > 0 } failed)
                MessageBox.Show(this, $"{failed[0]?["error"]}", $"Could not stop {what}", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
        catch (PkdException ex)
        {
            MessageBox.Show(this, ex.Message, $"Could not stop {what}", MessageBoxButton.OK, MessageBoxImage.Warning);
        }
        await ReloadDaemonPageAsync();
    }

    private async Task RunDaemonAsync(string method, object args, string failure)
    {
        try
        {
            await Pkd.CallAsync<JsonNode>(method, args);
        }
        catch (PkdException ex)
        {
            MessageBox.Show(this, ex.Message, failure, MessageBoxButton.OK, MessageBoxImage.Warning);
        }
        await ReloadDaemonPageAsync();
    }

    private void Expose_Click(object sender, RoutedEventArgs e)
    {
        if (!int.TryParse(ExposePortBox.Text.Trim(), out var port) || port is < 1 or > 65535)
        {
            MessageBox.Show(this, "A port is a number from 1 to 65535", "Expose", MessageBoxButton.OK, MessageBoxImage.Information);
            return;
        }
        var via = ExposeViaCombo.SelectedValue as string ?? "cloudflare_quick";
        ExposePortBox.Clear();
        _ = RunDaemonAsync("routes.start", new { via, local_port = port }, $"Could not expose :{port}");
    }

    private void DaemonCopy_Click(object sender, RoutedEventArgs e)
    {
        if (sender is Button { Tag: string address })
        {
            try { Clipboard.SetText(address); }
            catch (Exception ex) { System.Diagnostics.Debug.WriteLine($"Failed to copy: {ex.Message}"); }
        }
    }
}
