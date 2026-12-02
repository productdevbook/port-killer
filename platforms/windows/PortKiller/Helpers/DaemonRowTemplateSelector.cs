using System.Windows;
using System.Windows.Controls;
using PortKiller.Models;

namespace PortKiller.Helpers;

/// <summary>Picks the row layout of a daemon page from the row's Layout</summary>
public sealed class DaemonRowTemplateSelector : DataTemplateSelector
{
    public DataTemplate? Service { get; set; }
    public DataTemplate? Route { get; set; }
    public DataTemplate? Event { get; set; }
    public DataTemplate? Plain { get; set; }

    public override DataTemplate? SelectTemplate(object? item, DependencyObject container) =>
        item is DaemonRow row
            ? row.Layout switch
            {
                "service" => Service,
                "route" => Route,
                "event" => Event,
                _ => Plain,
            }
            : Plain;
}
