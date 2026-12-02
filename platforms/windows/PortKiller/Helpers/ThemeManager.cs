using System;
using System.Windows;
using Microsoft.Win32;

namespace PortKiller.Helpers;

/// <summary>
/// Follows the Windows app theme (Settings, Personalization, Colors, "Choose your mode"):
/// the token dictionary at index 0 of the application resources is swapped for the light
/// or dark one at startup and whenever the user changes the setting.
/// </summary>
public static class ThemeManager
{
    const string PersonalizeKey = @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

    static ResourceDictionary? _current;
    static bool _started;

    public static bool IsDark { get; private set; }

    /// <summary>Whether apps should draw light, per the registry; light when it can't be read</summary>
    public static bool SystemUsesLightTheme()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(PersonalizeKey);
            return key?.GetValue("AppsUseLightTheme") is not int value || value != 0;
        }
        catch
        {
            return true;
        }
    }

    /// <summary>Apply the current system theme and keep following it</summary>
    public static void Start()
    {
        if (_started)
            return;
        _started = true;
        Apply(dark: !SystemUsesLightTheme());
        SystemEvents.UserPreferenceChanged += (_, e) =>
        {
            if (e.Category is not (UserPreferenceCategory.General or UserPreferenceCategory.VisualStyle))
                return;
            var dark = !SystemUsesLightTheme();
            if (dark != IsDark)
                Application.Current?.Dispatcher.InvokeAsync(() => Apply(dark));
        };
    }

    public static void Apply(bool dark)
    {
        IsDark = dark;
        var merged = Application.Current.Resources.MergedDictionaries;
        var next = new ResourceDictionary
        {
            Source = new Uri($"/PortKiller;component/Themes/Tokens.{(dark ? "Dark" : "Light")}.xaml", UriKind.Relative),
        };
        if (_current is not null)
            merged.Remove(_current);
        merged.Insert(0, next);
        _current = next;
    }
}
