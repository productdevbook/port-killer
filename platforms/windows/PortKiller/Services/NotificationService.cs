using System;
using System.Windows;
using Hardcodet.Wpf.TaskbarNotification;

namespace PortKiller.Services;

/// <summary>
/// Desktop notifications as balloon tips on the tray icon: watched ports,
/// and alerts from pkd's automations.
/// </summary>
public class NotificationService
{
    private static readonly Lazy<NotificationService> _instance = new(() => new NotificationService());
    public static NotificationService Instance => _instance.Value;

    private bool _isInitialized;
    private TaskbarIcon? _trayIcon;

    private NotificationService()
    {
    }

    /// <summary>
    /// Initialize the notification service
    /// </summary>
    public void Initialize()
    {
        _isInitialized = true;
    }

    /// <summary>
    /// Show notifications on this tray icon
    /// </summary>
    public void Attach(TaskbarIcon trayIcon)
    {
        _trayIcon = trayIcon;
    }

    /// <summary>
    /// Send notification when a watched port starts
    /// </summary>
    public void NotifyPortStarted(int port, string processName)
    {
        Notify($"Port {port} started", processName);
    }

    /// <summary>
    /// Send notification when a watched port stops
    /// </summary>
    public void NotifyPortStopped(int port)
    {
        Notify($"Port {port} stopped", "No longer listening");
    }

    /// <summary>
    /// Send a general notification
    /// </summary>
    public void Notify(string title, string message)
    {
        if (!_isInitialized)
            return;

        System.Diagnostics.Debug.WriteLine($"📢 {title}: {message}");
        var icon = _trayIcon;
        if (icon is null)
            return;
        try
        {
            // Callers may be on a background thread (pkd's alert feed)
            Application.Current?.Dispatcher.BeginInvoke(() =>
                icon.ShowBalloonTip(title, message, BalloonIcon.Info));
        }
        catch
        {
            // Notifications are not critical
        }
    }

    public void Unregister()
    {
        _isInitialized = false;
        _trayIcon = null;
    }
}
